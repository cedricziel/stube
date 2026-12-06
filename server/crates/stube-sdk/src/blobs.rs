//! The blob storage contract: content-addressed, household-scoped bytes that modules
//! reference from their own objects (blob-storage design D1).

use std::fmt;

/// The BLAKE3 hash of a blob's content; its text form is 64 lowercase hex characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlobHash([u8; 32]);

/// A string that is not 64 lowercase hex characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a blob hash is 64 lowercase hex characters")]
pub struct InvalidBlobHash;

impl BlobHash {
    /// The hash with these raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::str::FromStr for BlobHash {
    type Err = InvalidBlobHash;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        fn nibble(c: u8) -> Result<u8, InvalidBlobHash> {
            match c {
                b'0'..=b'9' => Ok(c - b'0'),
                b'a'..=b'f' => Ok(c - b'a' + 10),
                _ => Err(InvalidBlobHash),
            }
        }
        let s = s.as_bytes();
        if s.len() != 64 {
            return Err(InvalidBlobHash);
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(s.chunks_exact(2)) {
            *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BlobHash({self})")
    }
}

/// The bytes of a blob a read asks for, as in an HTTP `Range` header (RFC 9110).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ByteRange {
    /// The whole blob.
    Full,
    /// From this offset to the end (`bytes=500-`).
    From(u64),
    /// From `first` to `last`, both inclusive (`bytes=0-499`); `last` may lie beyond the end.
    Bounded {
        /// The first byte.
        first: u64,
        /// The last byte, inclusive.
        last: u64,
    },
    /// The last this many bytes (`bytes=-500`).
    Suffix(u64),
}

impl ByteRange {
    /// The half-open byte range this selects in a blob of `size` bytes, or `None` when it
    /// is unsatisfiable (RFC 9110 §14.1.1). [`ByteRange::Full`] is always satisfiable.
    #[must_use]
    pub fn resolve(self, size: u64) -> Option<std::ops::Range<u64>> {
        let (first, end) = match self {
            Self::Full => return Some(0..size),
            Self::From(first) => (first, size),
            Self::Bounded { first, last } if first <= last => {
                (first, last.saturating_add(1).min(size))
            }
            Self::Bounded { .. } | Self::Suffix(0) => return None,
            Self::Suffix(length) => (size.saturating_sub(length), size),
        };
        (first < size).then_some(first..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";

    #[test]
    fn blob_hash_round_trips_lowercase_hex() {
        let hash: BlobHash = HEX.parse().unwrap();

        assert_eq!(hash.as_bytes()[0], 0xaf);
        assert_eq!(hash.as_bytes()[31], 0x62);
        assert_eq!(hash.to_string(), HEX);
        assert_eq!(BlobHash::from_bytes(*hash.as_bytes()), hash);
    }

    #[test]
    fn blob_hash_rejects_uppercase_short_and_non_hex() {
        let upper = HEX.to_uppercase();
        let short = &HEX[..63];
        let long = format!("{HEX}0");
        let non_hex = format!("g{}", &HEX[1..]);
        let multibyte = format!("é{}", &HEX[2..]);
        for bad in [upper.as_str(), short, &long, &non_hex, &multibyte, ""] {
            assert_eq!(bad.parse::<BlobHash>(), Err(InvalidBlobHash), "{bad}");
        }
    }

    #[test]
    fn byte_range_resolves_suffix_open_and_bounded() {
        assert_eq!(ByteRange::Full.resolve(5000), Some(0..5000));
        assert_eq!(ByteRange::Full.resolve(0), Some(0..0));
        assert_eq!(ByteRange::From(4000).resolve(5000), Some(4000..5000));
        assert_eq!(ByteRange::Suffix(500).resolve(5000), Some(4500..5000));
        // A suffix longer than the blob selects all of it.
        assert_eq!(ByteRange::Suffix(9000).resolve(5000), Some(0..5000));
        let bounded = |first, last| ByteRange::Bounded { first, last };
        assert_eq!(bounded(1000, 1999).resolve(5000), Some(1000..2000));
        assert_eq!(bounded(4999, 4999).resolve(5000), Some(4999..5000));
        // A last byte beyond the end is clamped to it.
        assert_eq!(bounded(4000, 99_999).resolve(5000), Some(4000..5000));
        assert_eq!(bounded(0, u64::MAX).resolve(5000), Some(0..5000));
    }

    #[test]
    fn byte_range_beyond_size_is_unsatisfiable() {
        let bounded = |first, last| ByteRange::Bounded { first, last };
        for range in [
            ByteRange::From(5000),
            ByteRange::From(u64::MAX),
            bounded(5000, 6000),
            bounded(2000, 1999),
            ByteRange::Suffix(0),
        ] {
            assert_eq!(range.resolve(5000), None, "{range:?}");
        }
        // An empty blob has no byte to select.
        assert_eq!(ByteRange::From(0).resolve(0), None);
        assert_eq!(ByteRange::Suffix(10).resolve(0), None);
        assert_eq!(bounded(0, 0).resolve(0), None);
    }
}
