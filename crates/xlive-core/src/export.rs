//! Offline WAV export.
//!
//! Decodes a session (optionally a sub-range and/or a channel subset) and
//! writes standard PCM WAV files in one of three layouts — one file per
//! channel (`Mono`), interleaved stereo pairs (`Pairs`), or a single
//! multichannel file (`Multi`). The source is streamed **once** and demuxed
//! into every output file simultaneously.
//!
//! Levels are never altered: a 32-bit export is a byte-faithful copy of the
//! decoded samples; 24- and 16-bit exports are a plain right-shift truncation
//! of the 24-bit-left-justified source (no normalisation, no dither).
//!
//! WAV uses 32-bit chunk sizes, so a single file is capped at ~4 GiB. Long
//! multichannel exports can exceed that — [`export`] returns a clear error
//! suggesting a narrower range or the mono/pairs layout instead.

use crate::error::{Error, Result};
use crate::pcm::{LinkedReader, PcmReader, PcmSource};
use crate::session::Session;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// One mono file per included channel.
    Mono,
    /// Interleaved stereo files from consecutive channel pairs.
    Pairs,
    /// One interleaved file with every included channel.
    Multi,
}

/// What to export and where.
pub struct ExportSpec {
    pub layout: Layout,
    /// 16, 24 or 32.
    pub bit_depth: u16,
    /// Inclusive start frame.
    pub start_frame: u64,
    /// Exclusive end frame.
    pub end_frame: u64,
    /// Included channel indices (0-based), in output order.
    pub channels: Vec<usize>,
    /// Display name per included channel (parallel to `channels`).
    pub names: Vec<String>,
    /// Base name (no extension) for the single multichannel file.
    pub multi_name: String,
    /// Destination directory (created if missing).
    pub dest: PathBuf,
    /// Marker fractions (0..1); when set, a `markers.csv` cue sheet is written.
    pub cue_markers: Option<Vec<f64>>,
}

/// Result of a successful export.
pub struct ExportOutcome {
    pub files: Vec<PathBuf>,
}

const MAX_WAV_BYTES: u64 = u32::MAX as u64 - 128;
const BLOCK: usize = 8192;

/// One output WAV (a group of source channels written together).
struct Out {
    writer: BufWriter<File>,
    path: PathBuf,
    /// Source channel indices feeding this file.
    chans: Vec<usize>,
}

/// Run the export, invoking `on_progress(fraction_0_to_1)` as frames are
/// written (coalesce on the caller side if you only want whole-percent ticks).
pub fn export<F: FnMut(f64)>(
    session: &Session,
    link: Option<&Session>,
    spec: &ExportSpec,
    mut on_progress: F,
) -> Result<ExportOutcome> {
    if !matches!(spec.bit_depth, 16 | 24 | 32) {
        return Err(Error::Unsupported {
            detail: format!("unsupported bit depth {}", spec.bit_depth),
        });
    }
    if spec.channels.is_empty() {
        return Err(Error::Unsupported {
            detail: "no channels selected for export".into(),
        });
    }

    // A linked pair exports as one stream: the partner's channels follow the
    // primary's (32-ch primary → channels 32+ come from the linked card).
    let mut reader = match link {
        Some(b) => PcmSource::Linked(LinkedReader::open(session, b)?),
        None => PcmSource::Single(PcmReader::open(session)?),
    };
    let src_channels = reader.channels();
    for &c in &spec.channels {
        if c >= src_channels {
            return Err(Error::Unsupported {
                detail: format!("channel {c} out of range (session has {src_channels})"),
            });
        }
    }

    let total_frames = reader.total_frames();
    let start = spec.start_frame.min(total_frames);
    let end = spec.end_frame.min(total_frames).max(start);
    let span_frames = end - start;
    let bytes_per = (spec.bit_depth / 8) as u64;

    std::fs::create_dir_all(&spec.dest).map_err(|e| Error::io(&spec.dest, e))?;

    // Build the output groups (channel-index lists) per layout.
    let groups: Vec<Vec<usize>> = match spec.layout {
        Layout::Mono => spec.channels.iter().map(|&c| vec![c]).collect(),
        Layout::Pairs => spec.channels.chunks(2).map(|c| c.to_vec()).collect(),
        Layout::Multi => vec![spec.channels.clone()],
    };

    // Per-file 4 GiB guard.
    for g in &groups {
        let data = span_frames * g.len() as u64 * bytes_per;
        if data > MAX_WAV_BYTES {
            return Err(Error::Unsupported {
                detail: format!(
                    "a single WAV would be {:.1} GB (>4 GB limit) — export a shorter range \
                     or use the Mono / Stereo-pairs layout",
                    data as f64 / 1e9
                ),
            });
        }
    }

    // A quick map from a source channel index to its slot in `spec.names`.
    let name_of = |chan: usize| -> &str {
        spec.channels
            .iter()
            .position(|&c| c == chan)
            .and_then(|i| spec.names.get(i))
            .map(|s| s.as_str())
            .unwrap_or("")
    };

    // Open every output file with its header.
    let mut outs: Vec<Out> = Vec::with_capacity(groups.len());
    for g in &groups {
        let fname = match spec.layout {
            Layout::Multi => format!("{}.wav", sanitize(&spec.multi_name)),
            Layout::Mono => format!("{}.wav", file_stem(name_of(g[0]), g[0])),
            Layout::Pairs => {
                if g.len() == 2 {
                    format!(
                        "{}-{}.wav",
                        file_stem(name_of(g[0]), g[0]),
                        file_stem(name_of(g[1]), g[1])
                    )
                } else {
                    format!("{}.wav", file_stem(name_of(g[0]), g[0]))
                }
            }
        };
        let path = spec.dest.join(uniquify(&spec.dest, &fname));
        let file = File::create(&path).map_err(|e| Error::io(&path, e))?;
        let mut writer = BufWriter::new(file);
        write_header(
            &mut writer,
            &path,
            g.len() as u16,
            reader.sample_rate(),
            spec.bit_depth,
            span_frames,
        )?;
        outs.push(Out { writer, path, chans: g.clone() });
    }

    // Stream the source once, demuxing each frame into every output file.
    reader.seek(start);
    let mut scratch: Vec<u8> = Vec::new();
    let mut block = vec![0i32; BLOCK * src_channels];
    let mut done: u64 = 0;
    while done < span_frames {
        let want = ((span_frames - done) as usize).min(BLOCK);
        let got = reader.read_frames(&mut block, &mut scratch, want)?;
        if got == 0 {
            break;
        }
        for o in &mut outs {
            for f in 0..got {
                let base = f * src_channels;
                for &c in &o.chans {
                    write_sample(&mut o.writer, block[base + c], spec.bit_depth, &o.path)?;
                }
            }
        }
        done += got as u64;
        on_progress(done as f64 / span_frames.max(1) as f64);
    }

    let mut files = Vec::with_capacity(outs.len());
    for mut o in outs {
        o.writer.flush().map_err(|e| Error::io(&o.path, e))?;
        files.push(o.path);
    }

    // Optional marker cue sheet.
    if let Some(markers) = &spec.cue_markers {
        let dur = session.duration_secs();
        let path = spec.dest.join("markers.csv");
        let mut w = BufWriter::new(File::create(&path).map_err(|e| Error::io(&path, e))?);
        writeln!(w, "marker,timecode,seconds").map_err(|e| Error::io(&path, e))?;
        for (i, &m) in markers.iter().enumerate() {
            let secs = m.clamp(0.0, 1.0) * dur;
            writeln!(w, "M{},{},{:.3}", i + 1, timecode(secs), secs)
                .map_err(|e| Error::io(&path, e))?;
        }
        w.flush().map_err(|e| Error::io(&path, e))?;
        files.push(path);
    }

    on_progress(1.0);
    Ok(ExportOutcome { files })
}

/// Write a 44-byte canonical PCM WAV header (`audioFormat = 1`).
fn write_header<W: Write>(
    w: &mut W,
    path: &Path,
    channels: u16,
    sample_rate: u32,
    bits: u16,
    frames: u64,
) -> Result<()> {
    let bytes_per = (bits / 8) as u32;
    let block_align = channels as u32 * bytes_per;
    let byte_rate = sample_rate * block_align;
    let data_size = (frames * block_align as u64) as u32;
    let riff_size = 36 + data_size;
    let io = |e| Error::io(path, e);
    w.write_all(b"RIFF").map_err(io)?;
    w.write_all(&riff_size.to_le_bytes()).map_err(io)?;
    w.write_all(b"WAVE").map_err(io)?;
    w.write_all(b"fmt ").map_err(io)?;
    w.write_all(&16u32.to_le_bytes()).map_err(io)?;
    w.write_all(&1u16.to_le_bytes()).map_err(io)?; // PCM integer
    w.write_all(&channels.to_le_bytes()).map_err(io)?;
    w.write_all(&sample_rate.to_le_bytes()).map_err(io)?;
    w.write_all(&byte_rate.to_le_bytes()).map_err(io)?;
    w.write_all(&(block_align as u16).to_le_bytes()).map_err(io)?;
    w.write_all(&bits.to_le_bytes()).map_err(io)?;
    w.write_all(b"data").map_err(io)?;
    w.write_all(&data_size.to_le_bytes()).map_err(io)?;
    Ok(())
}

/// Convert one source `i32` (24-bit data left-justified) to the target depth
/// and write it little-endian. Truncation only — never normalised.
#[inline]
fn write_sample<W: Write>(w: &mut W, s: i32, bits: u16, path: &Path) -> Result<()> {
    let io = |e| Error::io(path, e);
    match bits {
        16 => w.write_all(&((s >> 16) as i16).to_le_bytes()).map_err(io),
        24 => {
            let v = s >> 8;
            w.write_all(&[v as u8, (v >> 8) as u8, (v >> 16) as u8]).map_err(io)
        }
        _ => w.write_all(&s.to_le_bytes()).map_err(io),
    }
}

/// `HH:MM:SS.mmm`.
fn timecode(secs: f64) -> String {
    let s = secs.max(0.0);
    let h = (s / 3600.0).floor() as u64;
    let m = ((s % 3600.0) / 60.0).floor() as u64;
    let sec = s % 60.0;
    format!("{h:02}:{m:02}:{sec:06.3}")
}

/// File stem from a display name, falling back to `ch_<n>` (1-based).
fn file_stem(name: &str, chan: usize) -> String {
    let s = sanitize(name);
    if s.is_empty() {
        format!("ch_{}", chan + 1)
    } else {
        s
    }
}

/// Strip characters that are illegal in file names on common platforms.
fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Ensure a unique file name within `dir` by suffixing ` (2)`, ` (3)`, … .
fn uniquify(dir: &Path, fname: &str) -> String {
    if !dir.join(fname).exists() {
        return fname.to_string();
    }
    let (stem, ext) = match fname.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (fname.to_string(), String::new()),
    };
    for n in 2..10_000 {
        let cand = format!("{stem} ({n}){ext}");
        if !dir.join(&cand).exists() {
            return cand;
        }
    }
    fname.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    /// Export a short range from a real card session and validate the WAVs.
    /// Skips automatically when no test card is mounted.
    #[test]
    fn exports_valid_wav_from_real_card() {
        let folder = ["E:\\X_LIVE\\5C7D56D2", "D:\\X_LIVE\\5C7D56D2"]
            .iter()
            .map(Path::new)
            .find(|p| p.exists());
        let Some(folder) = folder else {
            eprintln!("no test card mounted — skipping export validation");
            return;
        };

        let session = Session::open(folder).unwrap();
        let sr = session.sample_rate() as u64;
        let total = session.selog.total_len_frames;
        let want = (sr / 2).min(total); // ~0.5 s

        let dest = std::env::temp_dir().join("xlive-export-test");
        let _ = std::fs::remove_dir_all(&dest);

        let spec = ExportSpec {
            layout: Layout::Mono,
            bit_depth: 24,
            start_frame: 0,
            end_frame: want,
            channels: vec![0, 1],
            names: vec!["Kick In".into(), "Snare".into()],
            multi_name: "test".into(),
            dest: dest.clone(),
            cue_markers: Some(vec![0.0, 0.5]),
        };

        let mut max_seen = 0.0f64;
        let out = export(&session, None, &spec, |p| max_seen = p).unwrap();
        assert!((max_seen - 1.0).abs() < 1e-6, "progress should reach 1.0");

        // 2 mono WAVs (sanitised names) + 1 cue sheet.
        assert_eq!(out.files.len(), 3);
        assert!(dest.join("Kick In.wav").exists());
        assert!(dest.join("Snare.wav").exists());
        assert!(dest.join("markers.csv").exists());

        // The WAV must be a valid 24-bit mono PCM file of the right length.
        let wav = dest.join("Kick In.wav");
        let mut f = File::open(&wav).unwrap();
        let info = crate::wav::read_header(&mut f, &wav).unwrap();
        assert_eq!(info.audio_format, 1);
        assert_eq!(info.channels, 1);
        assert_eq!(info.bits_per_sample, 24);
        assert_eq!(info.sample_rate, session.sample_rate());
        assert_eq!(info.frames(), want);

        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn multichannel_groups_all_channels_into_one_file() {
        let folder = ["E:\\X_LIVE\\5C7D56D2", "D:\\X_LIVE\\5C7D56D2"]
            .iter()
            .map(Path::new)
            .find(|p| p.exists());
        let Some(folder) = folder else {
            return;
        };
        let session = Session::open(folder).unwrap();
        let dest = std::env::temp_dir().join("xlive-export-multi-test");
        let _ = std::fs::remove_dir_all(&dest);
        let spec = ExportSpec {
            layout: Layout::Multi,
            bit_depth: 16,
            start_frame: 0,
            end_frame: 1024,
            channels: vec![0, 1, 2, 3],
            names: vec!["a".into(), "b".into(), "c".into(), "d".into()],
            multi_name: "mix".into(),
            dest: dest.clone(),
            cue_markers: None,
        };
        let out = export(&session, None, &spec, |_| {}).unwrap();
        assert_eq!(out.files.len(), 1);
        let wav = dest.join("mix.wav");
        let mut f = File::open(&wav).unwrap();
        let info = crate::wav::read_header(&mut f, &wav).unwrap();
        assert_eq!(info.channels, 4);
        assert_eq!(info.bits_per_sample, 16);
        assert_eq!(info.frames(), 1024);
        let _ = std::fs::remove_dir_all(&dest);
    }
}
