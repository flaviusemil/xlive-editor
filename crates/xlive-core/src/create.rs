//! Write a minimal, console-loadable X-Live session — the synthesised "test
//! session" used to validate (via a physical card round-trip) that the Wing
//! detects a session we authored.
//!
//! Produces a session folder named from a FAT-packed timestamp, a 2048-byte
//! `SE_LOG.BIN`, and one take `00000001.WAV` of a generated test tone laid out
//! exactly like a real card take: interleaved 32-bit PCM with the `data` chunk
//! beginning at `0x8000` behind a `JUNK` pad.
//!
//! The on-card WRITE format is **UNVALIDATED against real hardware** — that's
//! precisely what the test run confirms. This never overwrites an existing
//! folder.

use crate::error::{Error, Result};
use crate::selog::SELOG_SIZE;
use crate::time::Timestamp;
use std::f64::consts::PI;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Byte offset where `data` must begin in each take (validated on the card).
const DATA_OFFSET: u64 = 0x8000;

/// What to synthesise.
pub struct NewSessionSpec {
    pub channels: u32,
    pub sample_rate: u32,
    /// Per-channel length in frames.
    pub frames: u64,
    /// Calendar time → folder name (FAT-packed) and session id.
    pub timestamp: Timestamp,
    /// The `X_LIVE` directory to create the session folder under.
    pub xlive_dir: PathBuf,
    /// Test-tone frequency in Hz (0 = silence).
    pub tone_hz: f64,
}

pub struct NewSessionOutcome {
    pub folder: PathBuf,
    pub folder_name: String,
}

pub fn create_test_session<F: FnMut(f64)>(
    spec: &NewSessionSpec,
    mut on_progress: F,
) -> Result<NewSessionOutcome> {
    if spec.channels == 0 || spec.channels > 64 {
        return Err(Error::Unsupported {
            detail: format!("implausible channel count {}", spec.channels),
        });
    }
    if spec.sample_rate != 44100 && spec.sample_rate != 48000 {
        return Err(Error::Unsupported {
            detail: format!("unexpected sample rate {}", spec.sample_rate),
        });
    }

    let raw = spec.timestamp.to_raw();
    let folder_name = format!("{raw:08X}");
    let folder = spec.xlive_dir.join(&folder_name);
    if folder.exists() {
        return Err(Error::Unsupported {
            detail: format!("session folder {folder_name} already exists — try again in a moment"),
        });
    }
    std::fs::create_dir_all(&folder).map_err(|e| Error::io(&folder, e))?;

    let ch = spec.channels as u64;
    let interleaved = spec.frames * ch; // take_size[0]

    // ---- SE_LOG.BIN (validated numeric layout) ----
    let mut log = vec![0u8; SELOG_SIZE];
    put_u32(&mut log, 0, raw); // session id
    put_u32(&mut log, 4, spec.channels); // channel count
    put_u32(&mut log, 8, spec.sample_rate); // sample rate
    put_u32(&mut log, 12, raw); // session id (dup)
    put_u32(&mut log, 16, 1); // take count
    put_u32(&mut log, 20, 0); // marker count
    put_u32(&mut log, 24, spec.frames as u32); // total length (per-channel frames)
    put_u32(&mut log, 28, interleaved as u32); // take_size[0] = data bytes / 4
    let log_path = folder.join("SE_LOG.BIN");
    std::fs::write(&log_path, &log).map_err(|e| Error::io(&log_path, e))?;

    // ---- 00000001.WAV ----
    let take_path = folder.join("00000001.WAV");
    write_take(&take_path, spec, &mut on_progress)?;

    on_progress(1.0);
    Ok(NewSessionOutcome { folder, folder_name })
}

/// Write one take: 32-bit PCM `fmt `, a `JUNK` pad placing `data` at 0x8000,
/// then the interleaved generated tone (same signal on every channel).
fn write_take<F: FnMut(f64)>(path: &Path, spec: &NewSessionSpec, on_progress: &mut F) -> Result<()> {
    let ch = spec.channels as u64;
    let bits = 32u16;
    let block_align = spec.channels * (bits as u32 / 8); // ch * 4
    let byte_rate = spec.sample_rate * block_align;
    let data_size = (spec.frames * ch * 4) as u32;

    // data payload starts at 52 + junk_size (see module docs): 12 (RIFF) +
    // 24 (fmt) + 8 (JUNK header) + junk + 8 (data header).
    let junk_size = (DATA_OFFSET - 52) as u32;
    let file_len = DATA_OFFSET + data_size as u64;
    let riff_size = (file_len - 8) as u32;

    let f = std::fs::File::create(path).map_err(|e| Error::io(path, e))?;
    let mut w = BufWriter::new(f);
    let io = |e| Error::io(path, e);

    w.write_all(b"RIFF").map_err(io)?;
    w.write_all(&riff_size.to_le_bytes()).map_err(io)?;
    w.write_all(b"WAVE").map_err(io)?;
    w.write_all(b"fmt ").map_err(io)?;
    w.write_all(&16u32.to_le_bytes()).map_err(io)?;
    w.write_all(&1u16.to_le_bytes()).map_err(io)?; // PCM integer
    w.write_all(&(spec.channels as u16).to_le_bytes()).map_err(io)?;
    w.write_all(&spec.sample_rate.to_le_bytes()).map_err(io)?;
    w.write_all(&byte_rate.to_le_bytes()).map_err(io)?;
    w.write_all(&(block_align as u16).to_le_bytes()).map_err(io)?;
    w.write_all(&bits.to_le_bytes()).map_err(io)?;
    w.write_all(b"JUNK").map_err(io)?;
    w.write_all(&junk_size.to_le_bytes()).map_err(io)?;
    w.write_all(&vec![0u8; junk_size as usize]).map_err(io)?;
    w.write_all(b"data").map_err(io)?;
    w.write_all(&data_size.to_le_bytes()).map_err(io)?;

    // ---- generated tone ----
    let amp = 0.2_f64;
    let mut frame = vec![0u8; (ch * 4) as usize];
    for fr in 0..spec.frames {
        let s = if spec.tone_hz > 0.0 {
            let t = fr as f64 / spec.sample_rate as f64;
            ((amp * (2.0 * PI * spec.tone_hz * t).sin()) * 2_147_483_648.0)
                .clamp(i32::MIN as f64, i32::MAX as f64) as i32
        } else {
            0
        } & !0xFF; // 24-bit left-justified (clear low 8 bits)
        let b = s.to_le_bytes();
        for c in 0..ch as usize {
            frame[c * 4..c * 4 + 4].copy_from_slice(&b);
        }
        w.write_all(&frame).map_err(io)?;
        if fr % 4096 == 0 {
            on_progress(fr as f64 / spec.frames.max(1) as f64);
        }
    }
    w.flush().map_err(io)?;
    Ok(())
}

#[inline]
fn put_u32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    #[test]
    fn created_session_round_trips_through_our_reader() {
        let dir = std::env::temp_dir().join("xlive-create-test-xlive");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let spec = NewSessionSpec {
            channels: 8,
            sample_rate: 48000,
            frames: 48000, // 1 s
            timestamp: Timestamp {
                year: 2026,
                month: 6,
                day: 29,
                hour: 12,
                minute: 0,
                second: 0,
            },
            xlive_dir: dir.clone(),
            tone_hz: 440.0,
        };
        let out = create_test_session(&spec, |_| {}).unwrap();

        // Our own reader (the one that reads real card sessions) must accept it.
        let session = Session::open(&out.folder).unwrap();
        assert_eq!(session.channels(), 8);
        assert_eq!(session.sample_rate(), 48000);
        assert_eq!(session.selog.total_len_frames, 48000);
        assert_eq!(session.takes.len(), 1);

        // The take's `data` must be at 0x8000 with the right length.
        let info = session.take_header(&session.takes[0]).unwrap();
        assert_eq!(info.data_offset, 0x8000);
        assert_eq!(info.channels, 8);
        assert_eq!(info.bits_per_sample, 32);
        assert_eq!(info.frames(), 48000);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
