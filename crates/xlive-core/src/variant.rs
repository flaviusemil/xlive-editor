//! Recorder variant detection.
//!
//! The on-disk format is shared across the Behringer SD recorders, so the
//! variant is not a single explicit field. We resolve it from the signals we
//! have today and keep the door open for stronger heuristics (e.g. marker
//! conventions, channel topology) as we gather real cards of each kind.
//!
//! Status: the test card is a **Wing (W-Live)**. X32 (X-Live) and M32 (M-Live)
//! detection is not yet validated against real cards — `infer` is deliberately
//! conservative and returns [`Variant::Unknown`] rather than guessing wrong.

/// Which Behringer recorder produced a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// X32 + X-Live SD card.
    Xlive,
    /// M32 + M-Live SD card.
    Mlive,
    /// Wing built-in SD recorder (W-Live).
    Wlive,
    /// Could not be determined from available signals.
    Unknown,
}

impl Variant {
    /// Best-effort inference from header fields we can read today.
    ///
    /// Returns [`Variant::Unknown`] until we have validated, discriminating
    /// signals for each console. Do not branch critical logic on this yet.
    pub fn infer(_channels: u32, _sample_rate: u32) -> Variant {
        Variant::Unknown
    }
}

impl std::fmt::Display for Variant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Variant::Xlive => "X-Live (X32)",
            Variant::Mlive => "M-Live (M32)",
            Variant::Wlive => "W-Live (Wing)",
            Variant::Unknown => "unknown",
        };
        f.write_str(s)
    }
}
