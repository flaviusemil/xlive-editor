//! `xlive-core` — read, validate, and (later) export/import Behringer
//! **X-Live / W-Live** SD-card multitrack recordings.
//!
//! A card holds an `X_LIVE/` directory with one folder per session, named by a
//! packed 32-bit FAT timestamp. Each folder has a 2048-byte [`selog::SeLog`]
//! and one or more interleaved 32-bit PCM `.WAV` take chunks.
//!
//! ```no_run
//! let sessions = xlive_core::list_sessions(r"D:\X_LIVE")?;
//! for s in &sessions {
//!     println!("{} — {} ch @ {} Hz, {:.1}s",
//!         s.timestamp, s.channels(), s.sample_rate(), s.duration_secs());
//! }
//! # Ok::<(), xlive_core::Error>(())
//! ```
//!
//! All format facts here were validated against a real Wing card on
//! 2026-06-28; see the per-module docs for the specific offsets and the two
//! corrections to the originally-researched spec (`take_size` semantics and
//! the 0x8000 `data` offset via a `JUNK` chunk).

#[cfg(feature = "audio")]
pub mod audio;
pub mod create;
pub mod error;
pub mod export;
pub mod peaks;
pub mod pcm;
pub mod selog;
pub mod session;
pub mod time;
pub mod variant;
pub mod wav;

pub use create::{create_test_session, NewSessionOutcome, NewSessionSpec};
pub use error::{Error, Result};
pub use export::{export, ExportOutcome, ExportSpec, Layout};
pub use peaks::{
    compute_peaks, compute_peaks_progress, compute_peaks_range, compute_peaks_range_cb, Peaks,
    ProgressFn, ScanMode,
};
pub use pcm::PcmReader;
pub use selog::{Marker, SeLog};
pub use session::{list_sessions, Session, Take};
pub use time::Timestamp;
pub use variant::Variant;
pub use wav::WavInfo;
