//! X-Live session timestamp codec.
//!
//! A session id (and its folder name, as 8 hex chars) is a packed 32-bit
//! field using the classic FAT/MS-DOS date-time layout:
//!
//! ```text
//! bits 31..25  year - 1980   (7 bits)
//! bits 24..21  month  1..12  (4 bits)
//! bits 20..16  day    1..31  (5 bits)
//! bits 15..11  hour   0..23  (5 bits)
//! bits 10..5   minute 0..59  (6 bits)
//! bits  4..0   second / 2    (5 bits)
//! ```
//!
//! Validated against the real card: `0x5C7D85F1` → `2026-03-29 16:47:34`,
//! matching the Wing recorder display.

/// A decoded session timestamp. Calendar fields are not range-checked beyond
/// what the bit layout allows; an X-Live card always writes valid values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Timestamp {
    /// Decode a packed 32-bit session id into calendar fields.
    pub fn from_raw(raw: u32) -> Self {
        Timestamp {
            second: ((raw & 0x1F) * 2) as u8,
            minute: ((raw >> 5) & 0x3F) as u8,
            hour: ((raw >> 11) & 0x1F) as u8,
            day: ((raw >> 16) & 0x1F) as u8,
            month: ((raw >> 21) & 0x0F) as u8,
            year: 1980 + ((raw >> 25) & 0x7F) as u16,
        }
    }

    /// Re-encode calendar fields into the packed 32-bit session id.
    pub fn to_raw(self) -> u32 {
        ((self.year as u32 - 1980) << 25)
            | ((self.month as u32) << 21)
            | ((self.day as u32) << 16)
            | ((self.hour as u32) << 11)
            | ((self.minute as u32) << 5)
            | ((self.second as u32) / 2)
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_real_card_sessions() {
        // Ground truth from the Wing recorder photo + validated dump.
        assert_eq!(
            Timestamp::from_raw(0x5C7D85F1).to_string(),
            "2026-03-29 16:47:34"
        );
        assert_eq!(
            Timestamp::from_raw(0x5C4155E8).to_string(),
            "2026-02-01 10:47:16"
        );
    }

    #[test]
    fn roundtrips() {
        for raw in [0x5C7D85F1u32, 0x5C4155E8, 0x5C7D4906, 0x5C7D56D2] {
            assert_eq!(Timestamp::from_raw(raw).to_raw(), raw);
        }
    }
}
