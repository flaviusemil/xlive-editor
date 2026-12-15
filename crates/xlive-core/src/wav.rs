//! Minimal RIFF/WAVE header reader for X-Live take chunks.
//!
//! X-Live WAVs are plain PCM (`audioFormat == 1`, **not** WAVE_FORMAT_EXTENSIBLE),
//! 32-bit samples, with all channels interleaved in one file. Validated header
//! from the real card:
//!
//! ```text
//! audioFormat 1   channels 32   sampleRate 48000
//! byteRate 6144000   blockAlign 128   bitsPerSample 32
//! ```
//!
//! Crucially, the `data` chunk does **not** start at the canonical offset 44.
//! The recorder inserts a `JUNK` padding chunk after `fmt ` so that `data`
//! begins at a `0x8000` (32768-byte) sector boundary. A reader MUST walk the
//! RIFF chunk list and skip unknown chunks rather than assume a fixed offset.

use crate::error::{Error, Result};
use std::io::{Read, Seek, SeekFrom};

/// Parsed `fmt ` chunk plus the located `data` chunk extent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    pub audio_format: u16,
    pub channels: u16,
    pub sample_rate: u32,
    pub byte_rate: u32,
    pub block_align: u16,
    pub bits_per_sample: u16,
    /// Absolute byte offset of the first sample in the `data` chunk.
    pub data_offset: u64,
    /// Length of the `data` chunk in bytes.
    pub data_len: u64,
}

impl WavInfo {
    /// Number of interleaved 32-bit samples in `data` (all channels).
    pub fn interleaved_samples(&self) -> u64 {
        self.data_len / (self.bits_per_sample as u64 / 8)
    }

    /// Number of per-channel frames in `data`.
    pub fn frames(&self) -> u64 {
        if self.block_align == 0 {
            0
        } else {
            self.data_len / self.block_align as u64
        }
    }
}

fn read_exact_at<R: Read>(r: &mut R, buf: &mut [u8], path: &std::path::Path) -> Result<()> {
    r.read_exact(buf).map_err(|e| Error::io(path, e))
}

/// Read and parse the WAV header from `reader`, walking chunks until `data` is
/// found. Leaves the reader positioned at the start of the `data` chunk.
pub fn read_header<R: Read + Seek>(reader: &mut R, path: &std::path::Path) -> Result<WavInfo> {
    let mut riff = [0u8; 12];
    read_exact_at(reader, &mut riff, path)?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(Error::NotWave {
            path: path.to_path_buf(),
            detail: "missing RIFF/WAVE magic".into(),
        });
    }

    let mut fmt: Option<WavInfo> = None;
    let mut header = [0u8; 8];

    loop {
        if read_exact_at(reader, &mut header, path).is_err() {
            // Ran off the end without finding `data`.
            return Err(Error::NoDataChunk {
                path: path.to_path_buf(),
            });
        }
        let id = [header[0], header[1], header[2], header[3]];
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as u64;

        match &id {
            b"fmt " => {
                let mut f = vec![0u8; size as usize];
                read_exact_at(reader, &mut f, path)?;
                if f.len() < 16 {
                    return Err(Error::NotWave {
                        path: path.to_path_buf(),
                        detail: "fmt chunk too small".into(),
                    });
                }
                fmt = Some(WavInfo {
                    audio_format: u16::from_le_bytes([f[0], f[1]]),
                    channels: u16::from_le_bytes([f[2], f[3]]),
                    sample_rate: u32::from_le_bytes([f[4], f[5], f[6], f[7]]),
                    byte_rate: u32::from_le_bytes([f[8], f[9], f[10], f[11]]),
                    block_align: u16::from_le_bytes([f[12], f[13]]),
                    bits_per_sample: u16::from_le_bytes([f[14], f[15]]),
                    data_offset: 0,
                    data_len: 0,
                });
                // Chunks are word-aligned: skip a pad byte after an odd size.
                if size % 2 == 1 {
                    reader.seek(SeekFrom::Current(1)).map_err(|e| Error::io(path, e))?;
                }
            }
            b"data" => {
                let data_offset = reader
                    .stream_position()
                    .map_err(|e| Error::io(path, e))?;
                let mut info = fmt.ok_or_else(|| Error::NotWave {
                    path: path.to_path_buf(),
                    detail: "data chunk before fmt".into(),
                })?;
                info.data_offset = data_offset;
                info.data_len = size;
                return Ok(info);
            }
            // `JUNK` (sector-alignment padding) and anything else we don't model.
            _ => {
                let skip = size + (size % 2);
                reader
                    .seek(SeekFrom::Current(skip as i64))
                    .map_err(|e| Error::io(path, e))?;
            }
        }
    }
}
