use serde::{Deserialize, Serialize};

const GIB: u64 = 1024 * 1024 * 1024;

/// Model tier, chosen from host RAM (unified memory on Apple Silicon).
///
/// Spec bands are 4 to 7 GB (library only), 8 to 15 GB (standard), and 16 GB+ (large).
/// Machines report less than their nominal RAM (firmware and integrated GPUs reserve some),
/// so an "8 GB" laptop often shows 7.6 to 7.9 GiB. The thresholds below allow for that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Search and read the library with no chat model.
    LibraryOnly,
    Standard,
    Large,
}

impl Tier {
    pub const STANDARD_MIN_BYTES: u64 = 7 * GIB;
    pub const LARGE_MIN_BYTES: u64 = 14 * GIB + GIB / 2;

    pub fn from_ram_bytes(total_ram_bytes: u64) -> Self {
        if total_ram_bytes >= Self::LARGE_MIN_BYTES {
            Tier::Large
        } else if total_ram_bytes >= Self::STANDARD_MIN_BYTES {
            Tier::Standard
        } else {
            Tier::LibraryOnly
        }
    }

    /// True when a host at this tier can run a model built for `model_tier`.
    pub fn can_run(self, model_tier: Tier) -> bool {
        model_tier <= self
    }

    pub fn has_chat_model(self) -> bool {
        self != Tier::LibraryOnly
    }

    pub fn label(self) -> &'static str {
        match self {
            Tier::LibraryOnly => "Library only",
            Tier::Standard => "Standard",
            Tier::Large => "Large",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_gb_laptop_reporting_less_is_standard() {
        assert_eq!(Tier::from_ram_bytes(7_800_000_000), Tier::Standard);
        assert_eq!(Tier::from_ram_bytes(8 * GIB), Tier::Standard);
    }

    #[test]
    fn bands() {
        assert_eq!(Tier::from_ram_bytes(4 * GIB), Tier::LibraryOnly);
        assert_eq!(Tier::from_ram_bytes(6 * GIB), Tier::LibraryOnly);
        assert_eq!(Tier::from_ram_bytes(15 * GIB), Tier::Large);
        assert_eq!(Tier::from_ram_bytes(16 * GIB), Tier::Large);
    }

    #[test]
    fn can_run() {
        assert!(Tier::Large.can_run(Tier::Standard));
        assert!(!Tier::Standard.can_run(Tier::Large));
    }
}
