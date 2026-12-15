//! Parser for `SE_LOG.BIN` — the 2048-byte session log at the root of each
//! session folder.
//!
//! Layout (little-endian `u32`), validated against the real Wing card on
//! 2026-06-28 (see crate docs). Offsets in bytes:
//!
//! | Off | Field            | Notes                                              |
//! |----:|------------------|----------------------------------------------------|
//! | 0   | session id       | == folder name (packed FAT timestamp)              |
//! | 4   | channel count    | 8 / 16 / 32                                         |
//! | 8   | sample rate      | 44100 / 48000                                      |
//! | 12  | session id (dup) |                                                    |
//! | 16  | take count       | number of `.WAV` chunk files                       |
//! | 20  | marker count     |                                                    |
//! | 24  | total length     | per-channel frame count                            |
//! | 28  | take_size[256]   | per chunk: data bytes / 4 = interleaved 32-bit smp |
//! | 1052| marker region    | **UNVALIDATED** — see [`MARKER_REGION_OFFSET`]      |
//!
//! Key validated facts (do not regress):
//! * `take_size[i]` is the chunk's `data` byte length / 4, i.e. the number of
//!   interleaved 32-bit samples (all channels) in that chunk — NOT the file
//!   size on disk.
//! * `sum(take_size) / channels == total_length`. We assert this.

use crate::error::{Error, Result};

/// Size of `SE_LOG.BIN` in bytes.
pub const SELOG_SIZE: usize = 2048;

/// Number of slots in the `take_size` table (offset 28).
pub const MAX_TAKES: usize = 256;

/// Byte offset of the `take_size[256]` table.
const TAKE_SIZE_OFFSET: usize = 28;

/// Byte offset where the marker region begins (immediately after `take_size`).
///
/// **UNVALIDATED.** Every session on the test card has `marker_count == 0`, so
/// the marker position/name layout could not be confirmed against real bytes.
/// Source docs disagree (≈25 vs ≈100/125 marker cap; the name sub-region is
/// unclear). Marker positions are read as `u32` sample offsets starting here;
/// names are intentionally left for later once we have a card with markers.
pub const MARKER_REGION_OFFSET: usize = 1052;

/// A single marker. `name` is best-effort and may be empty until the name
/// sub-region is validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// Position within the recording, in per-channel frames (sample offset).
    pub position_samples: u32,
    /// Marker label. Currently always empty — see [`MARKER_REGION_OFFSET`].
    pub name: String,
}

/// Parsed contents of `SE_LOG.BIN`.
#[derive(Debug, Clone)]
pub struct SeLog {
    pub session_id: u32,
    pub session_id_dup: u32,
    pub channels: u32,
    pub sample_rate: u32,
    pub take_count: u32,
    pub marker_count: u32,
    /// Total recording length in per-channel frames.
    pub total_len_frames: u64,
    /// Interleaved 32-bit sample count for each take (length == `take_count`).
    pub take_sizes: Vec<u32>,
    /// Parsed markers (best-effort; see [`MARKER_REGION_OFFSET`]).
    pub markers: Vec<Marker>,
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

impl SeLog {
    /// Parse a `SE_LOG.BIN` byte buffer. `path` is only used for error context.
    pub fn parse(buf: &[u8], path: &std::path::Path) -> Result<SeLog> {
        if buf.len() < SELOG_SIZE {
            return Err(Error::TooSmall {
                path: path.to_path_buf(),
                expected: SELOG_SIZE,
                found: buf.len(),
            });
        }

        let session_id = read_u32(buf, 0);
        let channels = read_u32(buf, 4);
        let sample_rate = read_u32(buf, 8);
        let session_id_dup = read_u32(buf, 12);
        let take_count = read_u32(buf, 16);
        let marker_count = read_u32(buf, 20);
        let total_len_frames = read_u32(buf, 24) as u64;

        // Sanity-check the few fields we have strong expectations for. These
        // catch a mis-identified file early rather than producing garbage.
        if channels == 0 || channels > 64 {
            return Err(Error::Inconsistent {
                path: path.to_path_buf(),
                detail: format!("implausible channel count {channels}"),
            });
        }
        if sample_rate != 44100 && sample_rate != 48000 {
            return Err(Error::Inconsistent {
                path: path.to_path_buf(),
                detail: format!("unexpected sample rate {sample_rate}"),
            });
        }
        if take_count as usize > MAX_TAKES {
            return Err(Error::Inconsistent {
                path: path.to_path_buf(),
                detail: format!("take count {take_count} exceeds {MAX_TAKES}"),
            });
        }

        let take_sizes: Vec<u32> = (0..take_count as usize)
            .map(|i| read_u32(buf, TAKE_SIZE_OFFSET + i * 4))
            .collect();

        // Validated invariant: the interleaved samples across all takes,
        // divided by the channel count, equal the per-channel frame total.
        let total_interleaved: u64 = take_sizes.iter().map(|&s| s as u64).sum();
        if total_interleaved.is_multiple_of(channels as u64) {
            let frames = total_interleaved / channels as u64;
            if frames != total_len_frames {
                return Err(Error::Inconsistent {
                    path: path.to_path_buf(),
                    detail: format!(
                        "sum(take_size)/channels = {frames} != total_len {total_len_frames}"
                    ),
                });
            }
        }

        let markers = parse_markers(buf, marker_count);

        Ok(SeLog {
            session_id,
            session_id_dup,
            channels,
            sample_rate,
            take_count,
            marker_count,
            total_len_frames,
            take_sizes,
            markers,
        })
    }

    /// Recording duration in seconds.
    pub fn duration_secs(&self) -> f64 {
        self.total_len_frames as f64 / self.sample_rate as f64
    }

    /// Bytes per interleaved frame (all channels, 32-bit samples).
    pub fn frame_bytes(&self) -> u64 {
        self.channels as u64 * 4
    }
}

/// Best-effort marker parse. Reads `marker_count` `u32` sample positions from
/// [`MARKER_REGION_OFFSET`]. Names are not yet decoded (see that constant).
fn parse_markers(buf: &[u8], marker_count: u32) -> Vec<Marker> {
    let max_positions = (SELOG_SIZE - MARKER_REGION_OFFSET) / 4;
    let n = (marker_count as usize).min(max_positions);
    (0..n)
        .map(|i| Marker {
            position_samples: read_u32(buf, MARKER_REGION_OFFSET + i * 4),
            name: String::new(),
        })
        .collect()
}
