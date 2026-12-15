//! Real waveform peak extraction.
//!
//! Produces a per-channel amplitude overview for a session by decoding the
//! interleaved 32-bit PCM that spans the take chunks.
//!
//! ## Why a sequential scan (and not per-column sampling)
//!
//! A multi-gigabyte session lives on whatever the user plugged in — often a
//! slow external HDD or SD card where a *seek* costs ~100 ms but sequential
//! throughput is fine (tens of MB/s). An overview that probes a few short
//! windows per column issues thousands of tiny scattered reads; on such media
//! that is pathological (measured: 3,600 seeks ≈ 400 s for a 300-column
//! overview). So instead we stream each take's data region **sequentially** in
//! large blocks — one seek per take — and bin every frame into its output
//! column as it flows past. The cost is one linear pass over the bytes
//! (independent of the column count) and the result is exact: every sample is
//! seen, so no transient is missed and silent channels are unambiguous.
//!
//! Workers split the column range into contiguous chunks; each streams its own
//! frame sub-range. On single-spindle media pass `max_threads = 1` so the scan
//! stays one sequential stream rather than several heads thrashing one queue.
//!
//! Samples are read as little-endian `i32` and normalised by the full 32-bit
//! range. X-Live stores 24-bit audio left-justified in a 32-bit container, so
//! full-scale maps to ~1.0.

use crate::error::{Error, Result};
use crate::session::Session;
use crate::wav;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::thread;

/// Per-channel min/max amplitude overview (a true signed envelope body).
#[derive(Debug, Clone)]
pub struct Peaks {
    pub channels: usize,
    pub columns: usize,
    /// `min[channel][column]` / `max[channel][column]` — signed peak excursions
    /// normalised to −1.0..=1.0 (i32 sample / 2^31). The drawer fills between
    /// them; a meter reads the level as `max(|min|, |max|)`.
    pub min: Vec<Vec<f32>>,
    pub max: Vec<Vec<f32>>,
    /// Largest absolute peak across all channels (diagnostic).
    pub global_max: f32,
}

/// Normalisation reference: 2^31 (full 32-bit signed range).
const FULL_SCALE: f64 = 2_147_483_648.0;

/// Target size of each sequential read, in bytes. Large enough that the
/// per-read syscall/seek overhead is amortised on slow media, small enough to
/// stay cache-friendly. The actual frame count is this divided by the frame
/// stride (`channels * 4`).
const READ_CHUNK_BYTES: usize = 4 << 20; // 4 MiB

/// How to read the audio for the overview, chosen by the caller per medium.
///
/// Both strategies are informed by measurement on real media: this card-class
/// hardware sustains tens of MiB/s **sequentially** and handles a **large**
/// (≥256 KiB) seek+read in ~13–38 ms, but a *tiny* (32 KiB) random read costs
/// ~110 ms. So the right pattern depends on the medium, and either way we read
/// in chunks no smaller than ~256 KiB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanMode {
    /// Read every sample in one linear pass per take (one seek per take).
    /// Exact; cost is the whole file size at the medium's sequential rate.
    Sequential,
    /// Probe `windows` evenly-spaced contiguous windows of `block_frames` per
    /// column (so I/O is bounded by the column count, not the session length).
    /// Representative rather than exact. Tune per medium:
    /// * **SSD/NVMe** — many small spread windows (seeks are free → best
    ///   coverage), e.g. `windows: 12, block_frames: 256`.
    /// * **SD/USB/HDD** — one large window (amortises the costly seek with a
    ///   big contiguous read), e.g. `windows: 1, block_frames: 2048` (≈256 KiB).
    Subsample { windows: u64, block_frames: u64 },
}

/// One take's data extent on the shared frame axis (no open file handle —
/// each worker thread opens its own so probes can seek independently).
#[derive(Clone)]
struct LayoutMeta {
    path: PathBuf,
    data_offset: u64,
    frames: u64,
    start_frame: u64,
}

/// One worker's output: `(first_column, per-channel min rows, per-channel max
/// rows, local max |peak|)`. The disjoint column ranges are stitched in order.
type ColPartial = (usize, Vec<Vec<f32>>, Vec<Vec<f32>>, f32);

/// A progress sink for the streaming scan, called from each worker thread as
/// it finalises columns (left-to-right in time). Arguments:
/// `(first_col, min_rows, max_rows)` where `min_rows[ch]` / `max_rows[ch]` hold
/// the signed envelope for the freshly-completed columns starting at `first_col`
/// (a run of `min_rows[0].len()` columns), all channels of this scan half. Lets
/// the caller paint the waveform progressively and drive a determinate bar.
///
/// **Returns `false` to cancel** — the worker then stops reading and returns
/// what it has so far (a superseded/abandoned scan must not keep churning the
/// disk). Must be `Sync` (workers call it concurrently).
pub type ProgressFn<'a> = &'a (dyn Fn(usize, &[Vec<f32>], &[Vec<f32>]) -> bool + Sync);

/// How many finalised columns to accumulate before handing a batch to the
/// progress sink — a balance between UI smoothness and event/IPC overhead.
const PROGRESS_BATCH_COLS: usize = 16;

/// Whole-session peak overview, exact (sequential). Delegates to
/// [`compute_peaks_range`].
pub fn compute_peaks(session: &Session, columns: usize, max_threads: usize) -> Result<Peaks> {
    compute_peaks_range(session, columns, 0, u64::MAX, max_threads)
}

/// Like [`compute_peaks`] but streams progress (finalised-column batches) from
/// the worker threads — for a progress bar / progressive paint during the first
/// decode. `mode` picks the read strategy for the medium (see [`ScanMode`]).
pub fn compute_peaks_progress(
    session: &Session,
    columns: usize,
    max_threads: usize,
    mode: ScanMode,
    progress: ProgressFn,
) -> Result<Peaks> {
    compute_peaks_range_cb(session, columns, 0, u64::MAX, max_threads, mode, progress)
}

/// Compute a `columns`-wide signed min/max overview for the frame range
/// `start_frame..end_frame` (clamped to the stream) — used for zoom detail.
/// Exact (sequential): the windows are small, so a precise read is cheap.
///
/// `max_threads` caps the worker count: pass 1 on slow/removable media (a
/// single forward scan avoids multiple read-heads thrashing one SD queue) and
/// a few on fast fixed disks where parallel seeks genuinely help.
pub fn compute_peaks_range(
    session: &Session,
    columns: usize,
    start_frame: u64,
    end_frame: u64,
    max_threads: usize,
) -> Result<Peaks> {
    compute_peaks_range_cb(
        session,
        columns,
        start_frame,
        end_frame,
        max_threads,
        ScanMode::Sequential,
        &|_, _, _| true,
    )
}

/// Backing implementation of the range scan, with a read `mode` and a progress
/// sink. The public wrappers pass either a no-op or an event-emitting callback.
pub fn compute_peaks_range_cb(
    session: &Session,
    columns: usize,
    start_frame: u64,
    end_frame: u64,
    max_threads: usize,
    mode: ScanMode,
    progress: ProgressFn,
) -> Result<Peaks> {
    let channels = session.channels() as usize;
    let columns = columns.max(1);
    if channels == 0 {
        return Ok(Peaks { channels, columns, min: vec![], max: vec![], global_max: 0.0 });
    }

    // Resolve each take's data extent by parsing its WAV header (don't assume
    // the 0x8000 data offset), and lay them out on one contiguous frame axis.
    let mut meta: Vec<LayoutMeta> = Vec::with_capacity(session.takes.len());
    let mut cum = 0u64;
    for t in &session.takes {
        let mut f = File::open(&t.path).map_err(|e| Error::io(&t.path, e))?;
        let info = wav::read_header(&mut f, &t.path)?;
        // Byte strides below use the SE_LOG channel count; the frame count uses
        // this header's block_align. They must agree or offsets would be wrong —
        // cross-check both so a malformed take fails early and clearly rather
        // than reading past the data chunk.
        if info.channels as usize != channels {
            return Err(Error::Inconsistent {
                path: t.path.clone(),
                detail: format!(
                    "take WAV has {} channels but session declares {channels}",
                    info.channels
                ),
            });
        }
        if info.block_align as usize != channels * 4 {
            return Err(Error::Inconsistent {
                path: t.path.clone(),
                detail: format!(
                    "take WAV block_align {} != channels*4 ({}); frame stride and frame count disagree",
                    info.block_align,
                    channels * 4
                ),
            });
        }
        meta.push(LayoutMeta {
            path: t.path.clone(),
            data_offset: info.data_offset,
            frames: info.frames(),
            start_frame: cum,
        });
        cum += info.frames();
    }
    let total_frames = cum;

    if total_frames == 0 {
        return Ok(Peaks {
            channels,
            columns,
            min: vec![vec![0f32; columns]; channels],
            max: vec![vec![0f32; columns]; channels],
            global_max: 0.0,
        });
    }

    // The peak overview covers [start, end) of the stream (full session by default).
    let start = start_frame.min(total_frames);
    let end = end_frame.min(total_frames).max(start);
    let total_span = (end - start).max(1);

    // Caller decides the cap by media type; never exceed the cores or columns.
    let cores = thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let nthreads = max_threads.clamp(1, cores).min(columns);
    let chunk = columns.div_ceil(nthreads);

    // Each worker returns (first_column, per-channel min rows, max rows, local |peak|).
    let mut partials: Vec<ColPartial> = thread::scope(|s| {
        let mut handles = Vec::with_capacity(nthreads);
        for t in 0..nthreads {
            let lo = t * chunk;
            let hi = ((t + 1) * chunk).min(columns);
            if lo >= hi {
                break;
            }
            let meta = &meta;
            handles.push(s.spawn(move || match mode {
                ScanMode::Sequential => {
                    stream_columns(meta, channels, start, total_span, columns, lo, hi, progress)
                }
                ScanMode::Subsample { windows, block_frames } => subsample_columns(
                    meta,
                    channels,
                    total_frames,
                    start,
                    total_span,
                    columns,
                    lo,
                    hi,
                    windows.max(1),
                    block_frames.max(1),
                    progress,
                ),
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("peaks worker thread panicked"))
            .collect::<Result<Vec<_>>>()
    })?;

    // Stitch the disjoint column ranges back together in order.
    partials.sort_by_key(|(lo, _, _, _)| *lo);
    let mut min: Vec<Vec<f32>> = (0..channels).map(|_| Vec::with_capacity(columns)).collect();
    let mut max: Vec<Vec<f32>> = (0..channels).map(|_| Vec::with_capacity(columns)).collect();
    let mut global_max = 0f32;
    for (_, pmin, pmax, gmax) in &partials {
        for ch in 0..channels {
            min[ch].extend_from_slice(&pmin[ch]);
            max[ch].extend_from_slice(&pmax[ch]);
        }
        if *gmax > global_max {
            global_max = *gmax;
        }
    }

    Ok(Peaks { channels, columns, min, max, global_max })
}

/// Stream the column range `[lo, hi)` of a `columns`-wide overview.
///
/// Reads the take data covering this worker's frame sub-range **sequentially**
/// in large blocks (one seek per take), binning each frame into its output
/// column on the fly. Tracking the current column with a running boundary
/// cursor avoids a per-frame division. Empty columns (when `columns` exceeds
/// the frame span) stay zero. Opens its own file handles so it can run
/// concurrently with sibling workers.
#[allow(clippy::too_many_arguments)] // internal worker; args are the scan geometry
fn stream_columns(
    meta: &[LayoutMeta],
    channels: usize,
    start: u64,
    total_span: u64,
    columns: usize,
    lo: usize,
    hi: usize,
    progress: ProgressFn,
) -> Result<ColPartial> {
    let ncols = hi - lo;
    let mut out_min: Vec<Vec<f32>> = (0..channels).map(|_| vec![0f32; ncols]).collect();
    let mut out_max: Vec<Vec<f32>> = (0..channels).map(|_| vec![0f32; ncols]).collect();
    let mut global_max = 0f32;
    if ncols == 0 {
        return Ok((lo, out_min, out_max, global_max));
    }

    let frame_bytes = channels * 4;
    let frames_per_block = (READ_CHUNK_BYTES / frame_bytes).max(1);
    let mut buf = vec![0u8; frames_per_block * frame_bytes];

    // Frame range this worker owns: columns [lo, hi) over the [start, start+span) axis.
    let f_lo = start + (lo as u64) * total_span / columns as u64;
    let f_hi = start + (hi as u64) * total_span / columns as u64;

    // Frame at which absolute column `c` ends (exclusive).
    let col_end = |c: usize| start + ((c as u64) + 1) * total_span / columns as u64;

    // Running per-column accumulator (i64 to compare raw samples without float drift).
    let mut cmin = vec![0i64; channels];
    let mut cmax = vec![0i64; channels];
    let mut cur = lo; // current absolute column being filled
    let mut cur_end = col_end(cur);
    let mut seen = false; // whether the current column has any sample yet
    let mut batch_lo = lo; // first finalised column not yet handed to `progress`

    for m in meta {
        let take_lo = m.start_frame;
        let take_hi = m.start_frame + m.frames;
        let ov_lo = f_lo.max(take_lo);
        let ov_hi = f_hi.min(take_hi);
        if ov_lo >= ov_hi {
            continue;
        }
        let mut file = File::open(&m.path).map_err(|e| Error::io(&m.path, e))?;
        file.seek(SeekFrom::Start(m.data_offset + (ov_lo - take_lo) * frame_bytes as u64))
            .map_err(|e| Error::io(&m.path, e))?;

        let mut g = ov_lo;
        while g < ov_hi {
            let want = ((ov_hi - g) as usize).min(frames_per_block);
            let nbytes = want * frame_bytes;
            file.read_exact(&mut buf[..nbytes]).map_err(|e| Error::io(&m.path, e))?;

            for fi in 0..want {
                // Advance to the column this frame falls in (finalising those passed).
                while g >= cur_end && cur + 1 < hi {
                    // Write column `cur`'s accumulator into the output rows.
                    if seen {
                        let k = cur - lo;
                        for ch in 0..channels {
                            let lo_v = (cmin[ch] as f64 / FULL_SCALE) as f32;
                            let hi_v = (cmax[ch] as f64 / FULL_SCALE) as f32;
                            out_min[ch][k] = lo_v;
                            out_max[ch][k] = hi_v;
                            let amax = lo_v.abs().max(hi_v.abs());
                            if amax > global_max {
                                global_max = amax;
                            }
                        }
                    } // (unseen columns keep their initialised 0.0)
                    cur += 1;
                    cur_end = col_end(cur);
                    seen = false;
                    // Hand a batch of finalised columns to the progress sink;
                    // a `false` return means this scan was superseded — bail with
                    // what we have (it will be discarded by the caller's token).
                    if cur - batch_lo >= PROGRESS_BATCH_COLS {
                        if !emit_batch(&out_min, &out_max, lo, batch_lo, cur, progress) {
                            return Ok((lo, out_min, out_max, global_max));
                        }
                        batch_lo = cur;
                    }
                }
                let base = fi * frame_bytes;
                if !seen {
                    for ch in 0..channels {
                        let p = base + ch * 4;
                        let s = i32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]])
                            as i64;
                        cmin[ch] = s;
                        cmax[ch] = s;
                    }
                    seen = true;
                } else {
                    for ch in 0..channels {
                        let p = base + ch * 4;
                        let s = i32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]])
                            as i64;
                        if s < cmin[ch] {
                            cmin[ch] = s;
                        }
                        if s > cmax[ch] {
                            cmax[ch] = s;
                        }
                    }
                }
                g += 1;
            }
        }
    }
    // Finalise the last partially-filled column.
    if seen {
        let k = cur - lo;
        for ch in 0..channels {
            let lo_v = (cmin[ch] as f64 / FULL_SCALE) as f32;
            let hi_v = (cmax[ch] as f64 / FULL_SCALE) as f32;
            out_min[ch][k] = lo_v;
            out_max[ch][k] = hi_v;
            let amax = lo_v.abs().max(hi_v.abs());
            if amax > global_max {
                global_max = amax;
            }
        }
    }
    // Emit the trailing batch (everything not yet handed over, through `hi`).
    if batch_lo < hi {
        emit_batch(&out_min, &out_max, lo, batch_lo, hi, progress);
    }

    Ok((lo, out_min, out_max, global_max))
}

/// Hand the finalised columns `[from, to)` (absolute) to the progress sink,
/// copying each channel's slice out of the worker's `[lo, hi)`-based rows.
/// Returns the sink's keep-going flag (`false` ⇒ the caller should stop).
fn emit_batch(
    out_min: &[Vec<f32>],
    out_max: &[Vec<f32>],
    lo: usize,
    from: usize,
    to: usize,
    progress: ProgressFn,
) -> bool {
    if to <= from {
        return true;
    }
    let a = from - lo;
    let b = to - lo;
    let min_rows: Vec<Vec<f32>> = out_min.iter().map(|r| r[a..b].to_vec()).collect();
    let max_rows: Vec<Vec<f32>> = out_max.iter().map(|r| r[a..b].to_vec()).collect();
    progress(from, &min_rows, &max_rows)
}

/// Subsample the column range `[lo, hi)` (the [`ScanMode::Subsample`] worker).
///
/// For each column, probe `windows` evenly-spaced contiguous windows of
/// `block_frames` frames and take the true min/max across them. Total I/O is
/// bounded by the column count, not the session length. The caller tunes it per
/// medium (see `scan_plan`): seek-free SSD uses many small spread windows;
/// seek-bound SD/USB/HDD uses ONE large window per column (a big contiguous read
/// amortises the costly seek). Emits finalised columns to `progress` in batches,
/// same as the sequential worker, so the UI still paints progressively.
#[allow(clippy::too_many_arguments)] // internal worker; args are the scan geometry
fn subsample_columns(
    meta: &[LayoutMeta],
    channels: usize,
    total_frames: u64,
    start: u64,
    total_span: u64,
    columns: usize,
    lo: usize,
    hi: usize,
    windows: u64,
    block_frames: u64,
    progress: ProgressFn,
) -> Result<ColPartial> {
    let ncols = hi - lo;
    let mut out_min: Vec<Vec<f32>> = (0..channels).map(|_| vec![0f32; ncols]).collect();
    let mut out_max: Vec<Vec<f32>> = (0..channels).map(|_| vec![0f32; ncols]).collect();
    let mut global_max = 0f32;
    if ncols == 0 {
        return Ok((lo, out_min, out_max, global_max));
    }

    let mut files: Vec<File> = Vec::with_capacity(meta.len());
    for m in meta {
        files.push(File::open(&m.path).map_err(|e| Error::io(&m.path, e))?);
    }

    let frame_bytes = (channels * 4) as u64;
    let mut buf = vec![0u8; (block_frames as usize) * channels * 4];
    let mut col_min = vec![0i64; channels];
    let mut col_max = vec![0i64; channels];
    let mut batch_lo = lo;

    for col in lo..hi {
        let c0 = start + (col as u64) * total_span / columns as u64;
        let c1 = (start + ((col as u64) + 1) * total_span / columns as u64).max(c0 + 1);
        let span = c1 - c0;
        // Sentinels so the first sample sets the true min/max (consistent with
        // the sequential worker — no implicit clamp to zero).
        col_min.iter_mut().for_each(|m| *m = i64::MAX);
        col_max.iter_mut().for_each(|m| *m = i64::MIN);
        let mut any = false;

        for sub in 0..windows {
            let sf = c0 + sub * span / windows;
            if sf >= total_frames {
                break;
            }
            let idx = meta
                .iter()
                .rposition(|l| sf >= l.start_frame)
                .expect("a take always covers frame 0");
            let within = sf - meta[idx].start_frame;
            let avail = meta[idx].frames.saturating_sub(within);
            let n = block_frames.min(avail).min(c1 - sf) as usize;
            if n == 0 {
                continue;
            }
            let byte_off = meta[idx].data_offset + within * frame_bytes;
            files[idx]
                .seek(SeekFrom::Start(byte_off))
                .map_err(|e| Error::io(&meta[idx].path, e))?;
            files[idx]
                .read_exact(&mut buf[..n * channels * 4])
                .map_err(|e| Error::io(&meta[idx].path, e))?;

            for ch in 0..channels {
                let mut lo_v = col_min[ch];
                let mut hi_v = col_max[ch];
                let mut p = ch * 4;
                for _ in 0..n {
                    let s = i32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]) as i64;
                    if s < lo_v {
                        lo_v = s;
                    }
                    if s > hi_v {
                        hi_v = s;
                    }
                    p += channels * 4;
                }
                col_min[ch] = lo_v;
                col_max[ch] = hi_v;
            }
            any = true;
        }

        let k = col - lo;
        if any {
            for ch in 0..channels {
                let lo_v = (col_min[ch] as f64 / FULL_SCALE) as f32;
                let hi_v = (col_max[ch] as f64 / FULL_SCALE) as f32;
                out_min[ch][k] = lo_v;
                out_max[ch][k] = hi_v;
                let amax = lo_v.abs().max(hi_v.abs());
                if amax > global_max {
                    global_max = amax;
                }
            }
        } // (empty columns keep their initialised 0.0)

        if (col + 1) - batch_lo >= PROGRESS_BATCH_COLS {
            if !emit_batch(&out_min, &out_max, lo, batch_lo, col + 1, progress) {
                return Ok((lo, out_min, out_max, global_max));
            }
            batch_lo = col + 1;
        }
    }
    if batch_lo < hi {
        emit_batch(&out_min, &out_max, lo, batch_lo, hi, progress);
    }

    Ok((lo, out_min, out_max, global_max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create::{create_test_session, NewSessionSpec};
    use crate::time::Timestamp;

    /// Decode an overview of a small synthesised session (on the local temp
    /// disk, so it's fast and card-independent). Exercises the parallel column
    /// split + merge: the row widths prove the disjoint ranges are stitched
    /// back into a complete `columns`-wide result.
    #[test]
    fn parallel_overview_shape_and_content() {
        let dir = std::env::temp_dir().join("xlive-peaks-test-xlive");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let spec = NewSessionSpec {
            channels: 8,
            sample_rate: 48000,
            frames: 48000, // 1 s
            timestamp: Timestamp { year: 2026, month: 6, day: 30, hour: 9, minute: 0, second: 0 },
            xlive_dir: dir.clone(),
            tone_hz: 1000.0,
        };
        let out = create_test_session(&spec, |_| {}).unwrap();
        let session = Session::open(&out.folder).unwrap();

        let cols = 200;
        let pk = compute_peaks(&session, cols, 4).unwrap();
        assert_eq!(pk.channels, 8);
        assert_eq!(pk.max.len(), 8);
        assert_eq!(pk.min.len(), 8);
        for row in &pk.max {
            assert_eq!(row.len(), cols, "every column range must be stitched back");
        }
        // The tone is on every channel — none should read silent, and a sine
        // swings both ways so min must be negative and max positive.
        for ch in 0..8 {
            let hi = pk.max[ch].iter().cloned().fold(0f32, f32::max);
            let lo = pk.min[ch].iter().cloned().fold(0f32, f32::min);
            assert!(hi > 0.1, "channel {ch} max should carry the tone, got {hi}");
            assert!(lo < -0.1, "channel {ch} min should be negative, got {lo}");
        }
        // Deterministic regardless of the thread split.
        let pk2 = compute_peaks(&session, cols, 4).unwrap();
        assert_eq!(pk.max, pk2.max);
        assert_eq!(pk.min, pk2.min);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The progressive `peaks-chunk` batches must tile the output exactly — every
    /// column delivered once — and reassembling them must reproduce the envelope
    /// the function returns. This must hold for BOTH read strategies (the UI's
    /// progressive paint relies on it on SSD and HDD alike).
    #[test]
    fn progressive_chunks_tile_full_result() {
        let dir = std::env::temp_dir().join("xlive-peaks-progress-xlive");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let spec = NewSessionSpec {
            channels: 8,
            sample_rate: 48000,
            frames: 48000,
            timestamp: Timestamp { year: 2026, month: 6, day: 30, hour: 9, minute: 0, second: 0 },
            xlive_dir: dir.clone(),
            tone_hz: 1000.0,
        };
        let out = create_test_session(&spec, |_| {}).unwrap();
        let session = Session::open(&out.folder).unwrap();
        let cols = 200;

        let modes = [
            (ScanMode::Sequential, 1usize),
            (ScanMode::Subsample { windows: 12, block_frames: 256 }, 4usize),
            (ScanMode::Subsample { windows: 1, block_frames: 2048 }, 1usize),
        ];
        for (mode, threads) in modes {
            // Reassemble the streamed chunks into full-width rows + tally coverage.
            let chans = session.channels() as usize;
            let acc_min = std::sync::Mutex::new(vec![vec![0f32; cols]; chans]);
            let acc_max = std::sync::Mutex::new(vec![vec![0f32; cols]; chans]);
            let covered = std::sync::Mutex::new(vec![0u32; cols]);
            let cb = |from: usize, min: &[Vec<f32>], max: &[Vec<f32>]| {
                let n = min[0].len();
                let mut am = acc_min.lock().unwrap();
                let mut ax = acc_max.lock().unwrap();
                let mut cv = covered.lock().unwrap();
                for ch in 0..min.len() {
                    am[ch][from..from + n].copy_from_slice(&min[ch]);
                    ax[ch][from..from + n].copy_from_slice(&max[ch]);
                }
                for c in &mut cv[from..from + n] {
                    *c += 1;
                }
                true
            };
            let streamed = compute_peaks_progress(&session, cols, threads, mode, &cb).unwrap();

            assert_eq!(
                *acc_min.lock().unwrap(),
                streamed.min,
                "{mode:?}: chunks must reassemble the returned min rows"
            );
            assert_eq!(
                *acc_max.lock().unwrap(),
                streamed.max,
                "{mode:?}: chunks must reassemble the returned max rows"
            );
            assert!(
                covered.lock().unwrap().iter().all(|&c| c == 1),
                "{mode:?}: every column must be delivered exactly once"
            );
            // Either strategy must still find the tone (not read everything silent).
            let hi = streamed.max[0].iter().cloned().fold(0f32, f32::max);
            assert!(hi > 0.1, "{mode:?}: ch0 should carry the tone, got {hi}");
        }

        // Sequential is exact → identical to the plain whole-session compute.
        let full = compute_peaks(&session, cols, 1).unwrap();
        let seq =
            compute_peaks_progress(&session, cols, 1, ScanMode::Sequential, &|_, _, _| true).unwrap();
        assert_eq!(seq.min, full.min);
        assert_eq!(seq.max, full.max);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A progress sink returning `false` must stop the scan promptly (a
    /// superseded decode can't be allowed to keep churning the disk).
    #[test]
    fn cancel_via_progress_stops_early() {
        let dir = std::env::temp_dir().join("xlive-peaks-cancel-xlive");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let spec = NewSessionSpec {
            channels: 8,
            sample_rate: 48000,
            frames: 48000,
            timestamp: Timestamp { year: 2026, month: 6, day: 30, hour: 9, minute: 0, second: 0 },
            xlive_dir: dir.clone(),
            tone_hz: 1000.0,
        };
        let out = create_test_session(&spec, |_| {}).unwrap();
        let session = Session::open(&out.folder).unwrap();

        let cols = 400;
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let cb = |_: usize, _: &[Vec<f32>], _: &[Vec<f32>]| {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            false // cancel at the very first batch
        };
        let pk = compute_peaks_progress(&session, cols, 1, ScanMode::Sequential, &cb).unwrap();

        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1, "stops at first batch");
        // Only the first batch of columns can be populated; the rest stay zero.
        let filled = pk.max[0].iter().filter(|&&v| v != 0.0).count();
        assert!(
            filled <= PROGRESS_BATCH_COLS,
            "cancel must stop after ~one batch (filled {filled} of {cols})"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
