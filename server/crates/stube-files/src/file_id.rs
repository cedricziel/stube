//! Which file or folder on a disk an entry is: its device and inode number, as the rows of
//! a mount store them.
//!
//! Both use all 64 bits on some disks, and a column holds a signed number, so the bits are
//! kept and a number above `i64::MAX` is stored as a negative one. Earlier versions stored
//! `i64::MAX` for each of those. Such a row still belongs to its folder or file: it matches
//! any number that was cut this way, until the next full scan records the exact one.

/// A device and inode number, as stored.
pub(crate) type FileId = (i64, i64);

/// What earlier versions stored for every number above it.
const CUT: i64 = i64::MAX;

/// The device and inode number of `metadata`.
pub(crate) fn of(metadata: &std::fs::Metadata) -> FileId {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        stored(metadata.dev(), metadata.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        (0, 0)
    }
}

/// The device and inode number in `stat`, the same as [`of`] gives.
pub(crate) fn of_stat(stat: &rustix::fs::Stat) -> FileId {
    // A Mac's device number is a signed 32-bit one, which the standard library extends.
    #[cfg(target_vendor = "apple")]
    let device = i64::from(stat.st_dev).cast_unsigned();
    #[cfg(not(target_vendor = "apple"))]
    let device = stat.st_dev;
    stored(device, stat.st_ino)
}

/// How `device` and `inode` are stored. No two numbers become the same one.
pub(crate) fn stored(device: u64, inode: u64) -> FileId {
    (device.cast_signed(), inode.cast_signed())
}

/// Whether the row that stores `row` can be about `found`: the same numbers, or numbers an
/// earlier version cut.
pub(crate) fn matches(row: FileId, found: FileId) -> bool {
    let same = |row: i64, found: i64| row == found || (row == CUT && found < 0);
    same(row.0, found.0) && same(row.1, found.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: u64 = 1 << 63;

    #[test]
    fn both_ways_to_ask_give_the_same_numbers() {
        let folder = std::fs::File::open(".").unwrap();
        let stat = rustix::fs::fstat(&folder).unwrap();
        assert_eq!(of_stat(&stat), of(&folder.metadata().unwrap()));
    }

    #[test]
    fn large_numbers_stay_apart() {
        assert_ne!(stored(1, u64::MAX), stored(1, u64::MAX - 1));
        assert_ne!(stored(u64::MAX, 1), stored(u64::MAX - 1, 1));
        assert!(!matches(stored(1, LARGE), stored(1, LARGE + 1)));
    }

    #[test]
    fn a_number_cut_by_an_earlier_version_still_matches() {
        assert!(matches((7, CUT), stored(7, LARGE)));
        assert!(matches((7, CUT), stored(7, u64::MAX)));
        assert!(matches((CUT, 9), stored(LARGE, 9)));
        assert!(matches((CUT, CUT), stored(LARGE, u64::MAX)));
    }

    #[test]
    fn a_cut_number_matches_nothing_that_was_never_cut() {
        assert!(!matches((7, CUT), (7, 42)));
        assert!(!matches((7, CUT), stored(8, LARGE)));
        assert!(!matches((7, 42), stored(7, LARGE)));
    }
}
