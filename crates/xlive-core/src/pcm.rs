//! Seekable interleaved-PCM stream over a session's take chunks.
//!
//! The takes (`00000001.WAV`, …) are logically one continuous stream of
//! interleaved 32-bit samples (one `i32` per channel per frame). [`PcmReader`]
//! presents that stream with frame-accurate seek, transparently crossing take
//! boundaries (and skipping each take's `JUNK`-padded header via the real
//! `data` offset). It performs no mixing or resampling — that's the engine's job.

use crate::error::{Error, Result};
use crate::session::Session;
use crate::wav;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

struct Span {
    file: File,
    path: PathBuf,
    data_offset: u64,
    frames: u64,
    /// First global frame index covered by this take.
    start_frame: u64,
}

/// A frame-addressable reader over the concatenated take chunks.
pub struct PcmReader {
    channels: usize,
    sample_rate: u32,
    spans: Vec<Span>,
    total_frames: u64,
    pos: u64,
}

impl PcmReader {
    /// Open all takes of a session and lay them out on one frame axis.
    pub fn open(session: &Session) -> Result<PcmReader> {
        let channels = session.channels() as usize;
        let sample_rate = session.sample_rate();
        let mut spans = Vec::with_capacity(session.takes.len());
        let mut cum = 0u64;
        for t in &session.takes {
            let mut f = File::open(&t.path).map_err(|e| Error::io(&t.path, e))?;
            let info = wav::read_header(&mut f, &t.path)?;
            if info.channels as usize != channels {
                return Err(Error::Inconsistent {
                    path: t.path.clone(),
                    detail: format!(
                        "take WAV has {} channels but session declares {channels}",
                        info.channels
                    ),
                });
            }
            let frames = info.frames();
            spans.push(Span {
                file: f,
                path: t.path.clone(),
                data_offset: info.data_offset,
                frames,
                start_frame: cum,
            });
            cum += frames;
        }
        Ok(PcmReader {
            channels,
            sample_rate,
            spans,
            total_frames: cum,
            pos: 0,
        })
    }

    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Move the read position to `frame` (clamped to the stream length).
    pub fn seek(&mut self, frame: u64) {
        self.pos = frame.min(self.total_frames);
    }

    /// Read up to `max_frames` frames from the current position into `out`
    /// (interleaved `i32`; `out` must hold at least `max_frames * channels`).
    /// `scratch` is a caller-owned byte buffer reused across calls to avoid
    /// per-block allocation on the hot decode path. Returns the number of
    /// frames read (0 at end of stream) and advances the position.
    /// Transparently spans take boundaries.
    pub fn read_frames(
        &mut self,
        out: &mut [i32],
        scratch: &mut Vec<u8>,
        max_frames: usize,
    ) -> Result<usize> {
        let ch = self.channels;
        let mut filled = 0usize;
        while filled < max_frames && self.pos < self.total_frames {
            let idx = self
                .spans
                .iter()
                .rposition(|s| self.pos >= s.start_frame)
                .expect("a span always covers frame 0");
            let within = self.pos - self.spans[idx].start_frame;
            let avail = self.spans[idx].frames - within;
            let want = ((max_frames - filled) as u64).min(avail) as usize;
            if want == 0 {
                break;
            }
            let byte_off = self.spans[idx].data_offset + within * (ch as u64) * 4;
            let nbytes = want * ch * 4;
            if scratch.len() < nbytes {
                scratch.resize(nbytes, 0);
            }
            {
                let span = &mut self.spans[idx];
                span.file
                    .seek(SeekFrom::Start(byte_off))
                    .map_err(|e| Error::io(span.path.clone(), e))?;
                span.file
                    .read_exact(&mut scratch[..nbytes])
                    .map_err(|e| Error::io(span.path.clone(), e))?;
            }
            let base = filled * ch;
            for k in 0..(want * ch) {
                let b = k * 4;
                out[base + k] =
                    i32::from_le_bytes([scratch[b], scratch[b + 1], scratch[b + 2], scratch[b + 3]]);
            }
            filled += want;
            self.pos += want as u64;
        }
        Ok(filled)
    }
}

/// Two same-timestamp sessions (a Wing A/B card pair) presented as one
/// interleaved stream: A's channels first, then B's (e.g. 32 + 32 → 64).
pub struct LinkedReader {
    a: PcmReader,
    b: PcmReader,
    ca: usize,
    cb: usize,
    tmp_a: Vec<i32>,
    tmp_b: Vec<i32>,
}

impl LinkedReader {
    pub fn open(a: &Session, b: &Session) -> Result<LinkedReader> {
        let ra = PcmReader::open(a)?;
        let rb = PcmReader::open(b)?;
        let ca = ra.channels();
        let cb = rb.channels();
        Ok(LinkedReader { a: ra, b: rb, ca, cb, tmp_a: Vec::new(), tmp_b: Vec::new() })
    }

    fn channels(&self) -> usize {
        self.ca + self.cb
    }
    fn sample_rate(&self) -> u32 {
        self.a.sample_rate()
    }
    fn total_frames(&self) -> u64 {
        self.a.total_frames().min(self.b.total_frames())
    }
    fn position(&self) -> u64 {
        self.a.position()
    }
    fn seek(&mut self, frame: u64) {
        self.a.seek(frame);
        self.b.seek(frame);
    }
    fn read_frames(&mut self, out: &mut [i32], scratch: &mut Vec<u8>, max_frames: usize) -> Result<usize> {
        let total = self.ca + self.cb;
        if self.tmp_a.len() < max_frames * self.ca {
            self.tmp_a.resize(max_frames * self.ca, 0);
        }
        if self.tmp_b.len() < max_frames * self.cb {
            self.tmp_b.resize(max_frames * self.cb, 0);
        }
        // The shared byte `scratch` is reused sequentially across both reads.
        let ga = self.a.read_frames(&mut self.tmp_a, scratch, max_frames)?;
        let gb = self.b.read_frames(&mut self.tmp_b, scratch, max_frames)?;
        let got = ga.min(gb);
        for f in 0..got {
            out[f * total..f * total + self.ca]
                .copy_from_slice(&self.tmp_a[f * self.ca..f * self.ca + self.ca]);
            out[f * total + self.ca..f * total + total]
                .copy_from_slice(&self.tmp_b[f * self.cb..f * self.cb + self.cb]);
        }
        Ok(got)
    }
}

/// A playback source: one session, or a linked A/B pair as a single stream.
/// Same surface as [`PcmReader`] so the engine can hold either.
pub enum PcmSource {
    Single(PcmReader),
    Linked(LinkedReader),
}

impl PcmSource {
    pub fn channels(&self) -> usize {
        match self {
            Self::Single(r) => r.channels(),
            Self::Linked(l) => l.channels(),
        }
    }
    pub fn sample_rate(&self) -> u32 {
        match self {
            Self::Single(r) => r.sample_rate(),
            Self::Linked(l) => l.sample_rate(),
        }
    }
    pub fn total_frames(&self) -> u64 {
        match self {
            Self::Single(r) => r.total_frames(),
            Self::Linked(l) => l.total_frames(),
        }
    }
    pub fn position(&self) -> u64 {
        match self {
            Self::Single(r) => r.position(),
            Self::Linked(l) => l.position(),
        }
    }
    pub fn seek(&mut self, frame: u64) {
        match self {
            Self::Single(r) => r.seek(frame),
            Self::Linked(l) => l.seek(frame),
        }
    }
    pub fn read_frames(&mut self, out: &mut [i32], scratch: &mut Vec<u8>, max_frames: usize) -> Result<usize> {
        match self {
            Self::Single(r) => r.read_frames(out, scratch, max_frames),
            Self::Linked(l) => l.read_frames(out, scratch, max_frames),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::create::{create_test_session, NewSessionSpec};
    use crate::time::Timestamp;

    fn synth(dir: &std::path::Path, hz: f64) -> Session {
        std::fs::create_dir_all(dir).unwrap();
        let spec = NewSessionSpec {
            channels: 8,
            sample_rate: 48000,
            frames: 4096,
            timestamp: Timestamp { year: 2026, month: 6, day: 30, hour: 12, minute: 0, second: 0 },
            xlive_dir: dir.to_path_buf(),
            tone_hz: hz,
        };
        let out = create_test_session(&spec, |_| {}).unwrap();
        Session::open(&out.folder).unwrap()
    }

    /// A linked pair must present A's channels then B's, frame-aligned. Distinct
    /// tones make a swapped/mis-interleaved read fail the per-half assertions.
    #[test]
    fn linked_reader_concatenates_a_then_b() {
        let base = std::env::temp_dir().join("xlive-linked-test");
        let _ = std::fs::remove_dir_all(&base);
        let a = synth(&base.join("A"), 1000.0);
        let b = synth(&base.join("B"), 500.0);

        // Reference reads of each half on its own.
        let mut sc: Vec<u8> = Vec::new();
        let mut refa = vec![0i32; 64 * 8];
        let mut refb = vec![0i32; 64 * 8];
        PcmReader::open(&a).unwrap().read_frames(&mut refa, &mut sc, 64).unwrap();
        PcmReader::open(&b).unwrap().read_frames(&mut refb, &mut sc, 64).unwrap();

        let mut link = LinkedReader::open(&a, &b).unwrap();
        assert_eq!(link.channels(), 16);
        let mut out = vec![0i32; 64 * 16];
        let got = link.read_frames(&mut out, &mut sc, 64).unwrap();
        assert_eq!(got, 64);
        for f in 0..64 {
            assert_eq!(&out[f * 16..f * 16 + 8], &refa[f * 8..f * 8 + 8], "frame {f}: A half");
            assert_eq!(&out[f * 16 + 8..f * 16 + 16], &refb[f * 8..f * 8 + 8], "frame {f}: B half");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
