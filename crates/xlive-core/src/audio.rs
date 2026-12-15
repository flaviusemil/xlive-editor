//! Realtime audio playback engine (feature `audio`).
//!
//! Architecture (so it works on Windows/WASAPI and stays `Send + Sync` for use
//! as Tauri managed state):
//!
//! * a **producer** thread reads frames from a [`PcmReader`], downmixes the 32
//!   channels to a stereo `f32` monitor mix (honoring mute/solo) and pushes
//!   into an `rtrb` SPSC ring buffer;
//! * cpal's **audio callback** drains the ring into the device buffer and
//!   counts frames actually played (the playhead clock);
//! * a dedicated **stream** thread owns the cpal `Stream` (which is `!Send` on
//!   Windows) and just keeps it alive until shutdown.
//!
//! All control is via atomics in [`Shared`]; the public [`AudioEngine`] holds
//! no `!Send` types, so it can live behind a `Mutex` in app state.

use crate::error::{Error, Result};
use crate::pcm::{LinkedReader, PcmReader, PcmSource};
use crate::session::Session;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct Shared {
    playing: AtomicBool,
    shutdown: AtomicBool,
    /// Bumped on each seek; both producer and callback react to a change.
    seek_gen: AtomicU64,
    seek_target: AtomicU64,
    /// Set by the producer when the reader is exhausted; cleared on seek. The
    /// callback finishes playback once it drains the ring with this set.
    eos: AtomicBool,
    /// When set, playback wraps within [loop_start, loop_end) instead of stopping.
    loop_on: AtomicBool,
    /// Loop region in frames (defaults to the whole stream).
    loop_start: AtomicU64,
    loop_end: AtomicU64,
    /// Frames actually output by the callback — the UI playhead clock.
    played: AtomicU64,
    total_frames: u64,
    channels: usize,
    mute: Vec<AtomicBool>,
    solo: Vec<AtomicBool>,
    /// Per-channel linear gain (0..1) and pan (-1..1), and master gain, stored
    /// as `f32` bits in atomics for lock-free reads from the producer thread.
    gains: Vec<AtomicU32>,
    pans: Vec<AtomicU32>,
    master: AtomicU32,
    /// Live per-channel input peak level (0..1, f32 bits) + master L/R output
    /// peak, updated by the producer with decay for real-time metering.
    levels: Vec<AtomicU32>,
    out_l: AtomicU32,
    out_r: AtomicU32,
}

/// A playback engine bound to one session. Drop stops playback and joins threads.
pub struct AudioEngine {
    shared: Arc<Shared>,
    stream_thread: Option<JoinHandle<()>>,
    producer_thread: Option<JoinHandle<()>>,
    sample_rate: u32,
    total_frames: u64,
}

impl AudioEngine {
    /// Build the engine for one `session` and start its audio stream (paused).
    pub fn new(session: &Session) -> Result<AudioEngine> {
        Self::start(PcmSource::Single(PcmReader::open(session)?))
    }

    /// Build the engine for a linked A/B card pair (one combined 64-ch stream).
    pub fn new_linked(a: &Session, b: &Session) -> Result<AudioEngine> {
        Self::start(PcmSource::Linked(LinkedReader::open(a, b)?))
    }

    fn start(reader: PcmSource) -> Result<AudioEngine> {
        let channels = reader.channels();
        let sample_rate = reader.sample_rate();
        let total_frames = reader.total_frames();

        let shared = Arc::new(Shared {
            playing: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            seek_gen: AtomicU64::new(0),
            seek_target: AtomicU64::new(0),
            eos: AtomicBool::new(false),
            loop_on: AtomicBool::new(false),
            loop_start: AtomicU64::new(0),
            loop_end: AtomicU64::new(total_frames),
            played: AtomicU64::new(0),
            total_frames,
            channels,
            mute: (0..channels).map(|_| AtomicBool::new(false)).collect(),
            solo: (0..channels).map(|_| AtomicBool::new(false)).collect(),
            gains: (0..channels).map(|_| AtomicU32::new(1.0f32.to_bits())).collect(),
            pans: (0..channels).map(|_| AtomicU32::new(0.0f32.to_bits())).collect(),
            master: AtomicU32::new(1.0f32.to_bits()),
            levels: (0..channels).map(|_| AtomicU32::new(0.0f32.to_bits())).collect(),
            out_l: AtomicU32::new(0.0f32.to_bits()),
            out_r: AtomicU32::new(0.0f32.to_bits()),
        });

        // ~85 ms stereo ring buffer.
        let cap = (sample_rate as usize / 12) * 2;
        let (producer, consumer) = rtrb::RingBuffer::<f32>::new(cap.max(1024));

        // Stream thread owns the (!Send) cpal stream; reports build result back.
        let (tx, rx) = mpsc::channel::<std::result::Result<(), String>>();
        let stream_shared = shared.clone();
        let stream_thread = thread::spawn(move || {
            match build_stream(consumer, stream_shared.clone(), sample_rate) {
                Ok(stream) => {
                    if stream.play().is_err() {
                        let _ = tx.send(Err("failed to start audio stream".into()));
                        return;
                    }
                    let _ = tx.send(Ok(()));
                    // Keep the stream alive until shutdown.
                    while !stream_shared.shutdown.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(20));
                    }
                    drop(stream);
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        });

        match rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(Error::Audio(e)),
            Err(_) => return Err(Error::Audio("audio stream thread exited".into())),
        }

        // Producer thread: decode + downmix + fill the ring.
        let prod_shared = shared.clone();
        let mut producer = producer;
        let mut reader = reader;
        let producer_thread = thread::spawn(move || {
            let ch = prod_shared.channels;
            let sr = sample_rate as f32;
            let block = 1024usize;
            let mut src = vec![0i32; block * ch];
            let mut scratch: Vec<u8> = Vec::new();
            let mut block_peak = vec![0i64; ch];
            let mut seen_gen = 0u64;
            loop {
                if prod_shared.shutdown.load(Ordering::Relaxed) {
                    break;
                }
                let gen = prod_shared.seek_gen.load(Ordering::Acquire);
                if gen != seen_gen {
                    seen_gen = gen;
                    reader.seek(prod_shared.seek_target.load(Ordering::Relaxed));
                    prod_shared.eos.store(false, Ordering::Relaxed);
                }
                if !prod_shared.playing.load(Ordering::Relaxed)
                    || prod_shared.eos.load(Ordering::Relaxed)
                {
                    // Paused, or reader exhausted (waiting for the callback to
                    // drain the ring, or for a seek).
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let slots = producer.slots();
                if slots < 2 {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }
                let looping = prod_shared.loop_on.load(Ordering::Relaxed);
                let loop_start = prod_shared.loop_start.load(Ordering::Relaxed);
                let loop_end = prod_shared.loop_end.load(Ordering::Relaxed);
                let mut want = (slots / 2).min(block);
                if looping {
                    let pos = reader.position();
                    if pos >= loop_end {
                        // Reached the loop end — wrap to the loop start via the
                        // seek machinery (callback flushes the ring + the clock).
                        prod_shared.seek_target.store(loop_start, Ordering::Relaxed);
                        prod_shared.played.store(loop_start, Ordering::Relaxed);
                        prod_shared.seek_gen.fetch_add(1, Ordering::Release);
                        continue;
                    }
                    // Don't read past the loop end in one block.
                    want = want.min((loop_end - pos) as usize).max(1);
                }
                let got = reader.read_frames(&mut src, &mut scratch, want).unwrap_or(0);
                if got == 0 {
                    if looping {
                        prod_shared.seek_target.store(loop_start, Ordering::Relaxed);
                        prod_shared.played.store(loop_start, Ordering::Relaxed);
                        prod_shared.seek_gen.fetch_add(1, Ordering::Release);
                    } else {
                        prod_shared.eos.store(true, Ordering::Relaxed);
                    }
                    continue;
                }
                // Drop a block whose position a seek invalidated mid-read, so no
                // stale audio reaches the (already-flushed) ring.
                if prod_shared.seek_gen.load(Ordering::Acquire) != seen_gen {
                    continue;
                }
                let any_solo = prod_shared.solo.iter().any(|s| s.load(Ordering::Relaxed));
                let master = f32::from_bits(prod_shared.master.load(Ordering::Relaxed));
                block_peak.iter_mut().for_each(|p| *p = 0);
                let mut op_l = 0f32;
                let mut op_r = 0f32;
                for f in 0..got {
                    let frame = &src[f * ch..f * ch + ch];
                    let mut l = 0f32;
                    let mut r = 0f32;
                    let mut active = 0u32;
                    for (c, &s) in frame.iter().enumerate() {
                        // Per-channel input peak (pre-mute) for the meters.
                        let a = (s as i64).abs();
                        if a > block_peak[c] {
                            block_peak[c] = a;
                        }
                        let on = if any_solo {
                            prod_shared.solo[c].load(Ordering::Relaxed)
                        } else {
                            !prod_shared.mute[c].load(Ordering::Relaxed)
                        };
                        if on {
                            let gain = f32::from_bits(prod_shared.gains[c].load(Ordering::Relaxed));
                            let pan = f32::from_bits(prod_shared.pans[c].load(Ordering::Relaxed));
                            let val = (s as f32 / 2_147_483_648.0) * gain;
                            // Linear pan: centre (0) feeds both channels at unity, so
                            // the default mix matches the previous mono behaviour.
                            let lg = if pan <= 0.0 { 1.0 } else { 1.0 - pan };
                            let rg = if pan >= 0.0 { 1.0 } else { 1.0 + pan };
                            l += val * lg;
                            r += val * rg;
                            active += 1;
                        }
                    }
                    // Power-normalised stereo monitor mix (mute/solo · gain/pan · master).
                    let gn = if active > 0 { 1.0 / (active as f32).sqrt() } else { 0.0 };
                    let lo = (l * gn * master).clamp(-1.0, 1.0);
                    let ro = (r * gn * master).clamp(-1.0, 1.0);
                    op_l = op_l.max(lo.abs());
                    op_r = op_r.max(ro.abs());
                    let _ = producer.push(lo);
                    let _ = producer.push(ro);
                }
                // Publish meter levels: instant attack, time-based decay (~0.3 s
                // half-life) so the meters bounce smoothly at the poll rate.
                let decay = 0.5f32.powf((got as f32 / sr) / 0.3);
                for (c, &peak) in block_peak.iter().enumerate() {
                    let lvl = (peak as f64 / 2_147_483_648.0) as f32;
                    let prev = f32::from_bits(prod_shared.levels[c].load(Ordering::Relaxed));
                    prod_shared.levels[c].store(lvl.max(prev * decay).to_bits(), Ordering::Relaxed);
                }
                let pl = f32::from_bits(prod_shared.out_l.load(Ordering::Relaxed));
                prod_shared.out_l.store(op_l.max(pl * decay).to_bits(), Ordering::Relaxed);
                let pr = f32::from_bits(prod_shared.out_r.load(Ordering::Relaxed));
                prod_shared.out_r.store(op_r.max(pr * decay).to_bits(), Ordering::Relaxed);
            }
        });

        Ok(AudioEngine {
            shared,
            stream_thread: Some(stream_thread),
            producer_thread: Some(producer_thread),
            sample_rate,
            total_frames,
        })
    }

    pub fn play(&self) {
        self.shared.playing.store(true, Ordering::Relaxed);
    }
    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
    }
    pub fn stop(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.seek_frame(0);
    }
    pub fn set_loop(&self, enabled: bool) {
        self.shared.loop_on.store(enabled, Ordering::Relaxed);
    }
    /// Set the loop region (frames). `end` is clamped above `start`; an empty
    /// region falls back to the whole stream.
    pub fn set_loop_region(&self, start: u64, end: u64) {
        let s = start.min(self.total_frames);
        let e = end.min(self.total_frames);
        let (s, e) = if e > s { (s, e) } else { (0, self.total_frames) };
        self.shared.loop_start.store(s, Ordering::Relaxed);
        self.shared.loop_end.store(e, Ordering::Relaxed);
    }
    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }
    pub fn seek_frac(&self, frac: f64) {
        let f = (frac.clamp(0.0, 1.0) * self.total_frames as f64) as u64;
        self.seek_frame(f);
    }
    pub fn seek_frame(&self, frame: u64) {
        let f = frame.min(self.total_frames);
        self.shared.seek_target.store(f, Ordering::Relaxed);
        // Reflect the new position immediately so the UI playhead doesn't snap
        // back to the old spot for a frame before the callback catches up.
        self.shared.played.store(f, Ordering::Relaxed);
        self.shared.seek_gen.fetch_add(1, Ordering::Release);
    }
    /// Current playhead position as a 0..1 fraction (from the audio clock).
    pub fn position_frac(&self) -> f64 {
        if self.total_frames == 0 {
            return 0.0;
        }
        let p = self.shared.played.load(Ordering::Relaxed).min(self.total_frames);
        p as f64 / self.total_frames as f64
    }
    pub fn position_frames(&self) -> u64 {
        self.shared.played.load(Ordering::Relaxed)
    }
    pub fn set_mute(&self, ch: usize, v: bool) {
        if let Some(a) = self.shared.mute.get(ch) {
            a.store(v, Ordering::Relaxed);
        }
    }
    pub fn set_solo(&self, ch: usize, v: bool) {
        if let Some(a) = self.shared.solo.get(ch) {
            a.store(v, Ordering::Relaxed);
        }
    }
    pub fn set_gain(&self, ch: usize, v: f32) {
        if let Some(a) = self.shared.gains.get(ch) {
            // Faders reach +10 dB (~3.16x); allow boost, the mix still clamps.
            a.store(v.clamp(0.0, 4.0).to_bits(), Ordering::Relaxed);
        }
    }
    pub fn set_pan(&self, ch: usize, v: f32) {
        if let Some(a) = self.shared.pans.get(ch) {
            a.store(v.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }
    pub fn set_master(&self, v: f32) {
        self.shared.master.store(v.clamp(0.0, 4.0).to_bits(), Ordering::Relaxed);
    }
    /// Live per-channel input peak levels (0..1) for metering.
    pub fn levels(&self) -> Vec<f32> {
        self.shared
            .levels
            .iter()
            .map(|a| f32::from_bits(a.load(Ordering::Relaxed)))
            .collect()
    }
    /// Live master L/R output peak levels (0..1) for the master meter.
    pub fn out_levels(&self) -> (f32, f32) {
        (
            f32::from_bits(self.shared.out_l.load(Ordering::Relaxed)),
            f32::from_bits(self.shared.out_r.load(Ordering::Relaxed)),
        )
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.producer_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.stream_thread.take() {
            let _ = h.join();
        }
    }
}

/// Build the cpal output stream, draining `consumer` (stereo frames at the
/// session's `sample_rate`) into the default output device at whatever rate it
/// can be opened at.
fn build_stream(
    mut consumer: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    sample_rate: u32,
) -> std::result::Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default audio output device".to_string())?;

    // The device's f32 configs with at least a stereo pair. The session's rate
    // is used when one of them offers it; otherwise the device keeps its own
    // rate and the callback resamples (see pick_output_rate).
    let configs: Vec<cpal::SupportedStreamConfigRange> = device
        .supported_output_configs()
        .map_err(|e| format!("querying output configs: {e}"))?
        .filter(|c| c.channels() >= 2 && c.sample_format() == cpal::SampleFormat::F32)
        .collect();
    let ranges: Vec<(u32, u32)> =
        configs.iter().map(|c| (c.min_sample_rate().0, c.max_sample_rate().0)).collect();
    let default_rate = device.default_output_config().ok().map(|c| c.sample_rate().0);
    let device_rate = pick_output_rate(sample_rate, &ranges, default_rate)
        .ok_or_else(|| "the default audio output has no f32 stereo format".to_string())?;
    let supported = configs
        .into_iter()
        .find(|c| c.min_sample_rate().0 <= device_rate && device_rate <= c.max_sample_rate().0)
        .ok_or_else(|| "the default audio output has no f32 stereo format".to_string())?
        .with_sample_rate(cpal::SampleRate(device_rate));

    let out_channels = supported.channels() as usize;
    let config: cpal::StreamConfig = supported.config();

    let mut resampler = Resampler::new(sample_rate, device_rate);
    let mut seen_gen = 0u64;
    let cb_shared = shared.clone();
    device
        .build_output_stream(
            &config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let gen = cb_shared.seek_gen.load(Ordering::Acquire);
                if gen != seen_gen {
                    seen_gen = gen;
                    while consumer.pop().is_ok() {}
                    resampler.reset();
                    cb_shared
                        .played
                        .store(cb_shared.seek_target.load(Ordering::Relaxed), Ordering::Relaxed);
                }
                if !cb_shared.playing.load(Ordering::Relaxed) {
                    for s in data.iter_mut() {
                        *s = 0.0;
                    }
                    return;
                }
                // Session frames taken from the ring: the playhead clock counts
                // these, not device frames, so it keeps real time at any
                // device rate.
                let mut played = 0u64;
                let mut underran = false;
                let mut i = 0;
                // Pop a stereo pair only when both are present, so an odd
                // ring count can never desync L/R.
                let mut pull = || {
                    if consumer.slots() >= 2 {
                        Some([consumer.pop().unwrap_or(0.0), consumer.pop().unwrap_or(0.0)])
                    } else {
                        None
                    }
                };
                while i + out_channels <= data.len() {
                    match resampler.next(&mut pull, &mut played) {
                        Some([l, r]) => {
                            for c in 0..out_channels {
                                data[i + c] = match c {
                                    0 => l,
                                    1 => r,
                                    _ => 0.0,
                                };
                            }
                        }
                        None => {
                            for c in 0..out_channels {
                                data[i + c] = 0.0;
                            }
                            underran = true;
                        }
                    }
                    i += out_channels;
                }
                // Zero any trailing partial frame.
                while i < data.len() {
                    data[i] = 0.0;
                    i += 1;
                }
                if played > 0 {
                    cb_shared.played.fetch_add(played, Ordering::Relaxed);
                }
                // End of stream: reader exhausted and ring drained — finish,
                // parking the playhead exactly at the end.
                if underran && cb_shared.eos.load(Ordering::Relaxed) {
                    cb_shared.played.store(cb_shared.total_frames, Ordering::Relaxed);
                    cb_shared.playing.store(false, Ordering::Relaxed);
                }
            },
            move |e| eprintln!("audio stream error: {e}"),
            None,
        )
        .map_err(|e| format!("building output stream: {e}"))
}

/// The rate to open the output device at for a session recorded at
/// `session_rate`. `f32_ranges` are the (min, max) sample-rate ranges of the
/// device's f32 configs with at least two channels; `default_rate` is the rate
/// the device runs at by default.
///
/// The session's own rate when the device offers it, so nothing is resampled.
/// Otherwise the rate the device already runs at: WASAPI shared mode offers
/// only that one (an interface set to 192 kHz offers 192 kHz and nothing
/// else), and the [`Resampler`] makes up the difference. `None` only when the
/// device has no usable config at all.
fn pick_output_rate(
    session_rate: u32,
    f32_ranges: &[(u32, u32)],
    default_rate: Option<u32>,
) -> Option<u32> {
    let offers = |rate: u32| f32_ranges.iter().any(|&(lo, hi)| lo <= rate && rate <= hi);
    if offers(session_rate) {
        return Some(session_rate);
    }
    if let Some(rate) = default_rate.filter(|&r| offers(r)) {
        return Some(rate);
    }
    // No default to go by: the offered rate nearest the session's.
    f32_ranges
        .iter()
        .map(|&(lo, hi)| session_rate.clamp(lo, hi))
        .min_by_key(|&rate| rate.abs_diff(session_rate))
}

/// Converts the stereo monitor mix from the session's rate to the device's.
///
/// Four-point cubic (Catmull-Rom) interpolation, run inside the audio
/// callback: no allocation, no locks, and the ring and the playhead clock stay
/// in session frames. This is the monitor path only - exports never pass
/// through it. At equal rates every frame comes out exactly as it went in.
struct Resampler {
    /// Source frames advanced per output frame (session rate / device rate).
    step: f64,
    /// Where the next output falls between `h[1]` and `h[2]`; a whole part
    /// means that many source frames are still to be pulled first.
    phase: f64,
    /// The four source frames around the current position, oldest first.
    h: [[f32; 2]; 4],
}

impl Resampler {
    fn new(src_rate: u32, dst_rate: u32) -> Resampler {
        Resampler { step: src_rate as f64 / dst_rate as f64, phase: 3.0, h: [[0.0; 2]; 4] }
    }

    /// Forget everything heard so far (after a seek).
    fn reset(&mut self) {
        // Three frames to pull before the first output, which is then exactly
        // the first frame after the seek.
        self.phase = 3.0;
        self.h = [[0.0; 2]; 4];
    }

    /// The next output frame, pulling source frames from `pull` as needed and
    /// counting each one in `consumed`. `None` when the source has run dry;
    /// nothing is lost, and the next call carries on from the same point.
    fn next(
        &mut self,
        pull: &mut impl FnMut() -> Option<[f32; 2]>,
        consumed: &mut u64,
    ) -> Option<[f32; 2]> {
        while self.phase >= 1.0 {
            let frame = pull()?;
            self.h = [self.h[1], self.h[2], self.h[3], frame];
            self.phase -= 1.0;
            *consumed += 1;
        }
        let t = self.phase as f32;
        let mut out = [0.0f32; 2];
        for (c, o) in out.iter_mut().enumerate() {
            let (y0, y1, y2, y3) = (self.h[0][c], self.h[1][c], self.h[2][c], self.h[3][c]);
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            *o = ((c3 * t + c2) * t + c1) * t + y1;
        }
        self.phase += self.step;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- which rate the device is opened at

    #[test]
    fn opens_the_device_at_the_session_rate_when_it_offers_it() {
        assert_eq!(pick_output_rate(48_000, &[(44_100, 192_000)], Some(44_100)), Some(48_000));
    }

    /// The bug: a Focusrite set to 192 kHz offers WASAPI only 192 kHz, and a
    /// 48 kHz session then had no engine at all.
    #[test]
    fn opens_the_device_at_its_own_rate_when_it_lacks_the_session_rate() {
        assert_eq!(pick_output_rate(48_000, &[(192_000, 192_000)], Some(192_000)), Some(192_000));
    }

    #[test]
    fn takes_the_nearest_offered_rate_when_the_default_is_not_an_f32_rate() {
        assert_eq!(pick_output_rate(48_000, &[(88_200, 96_000)], Some(192_000)), Some(88_200));
        assert_eq!(pick_output_rate(48_000, &[(8_000, 44_100)], None), Some(44_100));
    }

    #[test]
    fn no_rate_when_the_device_has_no_f32_stereo_config() {
        assert_eq!(pick_output_rate(48_000, &[], Some(192_000)), None);
    }

    // ---- the resampler

    /// Run `rs` over `src` until it runs dry, returning (output, frames consumed).
    fn drain(rs: &mut Resampler, src: &[[f32; 2]]) -> (Vec<[f32; 2]>, u64) {
        let mut it = src.iter().copied();
        let mut pull = || it.next();
        let mut consumed = 0u64;
        let mut out = Vec::new();
        while let Some(f) = rs.next(&mut pull, &mut consumed) {
            out.push(f);
        }
        (out, consumed)
    }

    fn ramp(n: usize) -> Vec<[f32; 2]> {
        (0..n).map(|i| [i as f32, -(i as f32)]).collect()
    }

    fn sine(freq: f64, rate: f64, n: usize) -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let v = (std::f64::consts::TAU * freq * i as f64 / rate).sin() as f32;
                [v, -v]
            })
            .collect()
    }

    #[test]
    fn equal_rates_pass_frames_through_unchanged() {
        let src = ramp(100);
        let (out, consumed) = drain(&mut Resampler::new(48_000, 48_000), &src);
        // The last two frames stay behind as the interpolator's look-ahead.
        assert_eq!(out, src[..98]);
        assert_eq!(consumed, 100);
    }

    #[test]
    fn four_times_the_rate_gives_four_frames_out_per_frame_in() {
        let src = sine(1_000.0, 48_000.0, 1_000);
        let (out, consumed) = drain(&mut Resampler::new(48_000, 192_000), &src);
        assert_eq!(consumed, 1_000);
        // 998 usable source frames (two are look-ahead), four outputs each.
        assert_eq!(out.len(), 998 * 4);
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_shape_when_upsampled() {
        let src = sine(1_000.0, 48_000.0, 2_000);
        let (out, _) = drain(&mut Resampler::new(48_000, 192_000), &src);
        let want = sine(1_000.0, 192_000.0, out.len());
        assert!(out.len() > 7_900, "only {} frames out", out.len());
        // The stream starts from silence, not from the tone's earlier samples,
        // so the curve through the first source frame is not the tone's yet.
        for (i, (got, want)) in out.iter().zip(&want).enumerate().skip(4) {
            assert!((got[0] - want[0]).abs() < 1e-3, "left frame {i}: {} vs {}", got[0], want[0]);
            assert!((got[1] - want[1]).abs() < 1e-3, "right frame {i}: {} vs {}", got[1], want[1]);
        }
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_shape_when_downsampled() {
        let src = sine(1_000.0, 48_000.0, 4_800);
        let (out, _) = drain(&mut Resampler::new(48_000, 44_100), &src);
        let want = sine(1_000.0, 44_100.0, out.len());
        assert!(out.len() > 4_400, "only {} frames out", out.len());
        for (i, (got, want)) in out.iter().zip(&want).enumerate() {
            assert!((got[0] - want[0]).abs() < 1e-3, "frame {i}: {} vs {}", got[0], want[0]);
        }
    }

    /// The ring running dry mid-stream (an underrun) must not lose or repeat
    /// anything: fed in two halves, the output is the same as fed in one piece.
    #[test]
    fn running_dry_loses_nothing() {
        let src = sine(440.0, 48_000.0, 600);
        let (whole, whole_consumed) = drain(&mut Resampler::new(48_000, 192_000), &src);

        let mut rs = Resampler::new(48_000, 192_000);
        let (mut halves, c1) = drain(&mut rs, &src[..251]);
        let (rest, c2) = drain(&mut rs, &src[251..]);
        halves.extend(rest);

        assert_eq!(whole.len(), 598 * 4);
        assert_eq!(halves, whole);
        assert_eq!(c1 + c2, whole_consumed);
    }

    #[test]
    fn reset_starts_again_from_the_next_frame() {
        let mut rs = Resampler::new(48_000, 192_000);
        drain(&mut rs, &ramp(50));
        rs.reset();
        let fresh = [[7.0, -7.0], [8.0, -8.0], [9.0, -9.0], [10.0, -10.0]];
        let (out, _) = drain(&mut rs, &fresh);
        assert_eq!(out[0], [7.0, -7.0]);
    }

    // ---- the real device

    /// Needs a sound card and a recording, so it only runs when asked:
    ///   XLIVE_TEST_SESSION=D:\X_LIVE\5C7D4906 cargo test -p xlive-core --features audio -- --ignored
    /// Plays one second out loud and checks the playhead moved one second,
    /// whatever rate the output device is set to.
    #[test]
    #[ignore]
    fn the_playhead_keeps_real_time_on_the_default_device() {
        let path = std::env::var("XLIVE_TEST_SESSION").expect("set XLIVE_TEST_SESSION to a session folder");
        let session = Session::open(&path).expect("opening the session");
        let engine = AudioEngine::new(&session).expect("starting the engine");
        engine.play();
        thread::sleep(Duration::from_millis(1_000));
        let frames = engine.position_frames();
        engine.stop();
        let secs = frames as f64 / engine.sample_rate() as f64;
        assert!((0.8..=1.1).contains(&secs), "played {secs:.3} s of audio in one second");
    }
}
