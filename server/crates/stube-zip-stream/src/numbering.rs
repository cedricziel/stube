//! Unique names inside one archive, and the name of the report of what was left out.

use std::collections::HashSet;

const REPORT: &str = "_stube-skipped";

/// The path for a report of left-out items: `_stube-skipped.txt`, or the first
/// `_stube-skipped-N.txt` that neither an entry nor a folder of that name holds.
#[must_use]
pub fn skipped_report_path<S: std::hash::BuildHasher>(
    existing: &HashSet<String, S>,
) -> Option<String> {
    let base = format!("{REPORT}.txt");
    if !existing.contains(&base) && !existing.contains(&format!("{base}/")) {
        return Some(base);
    }
    let mut suffix = 1_u64;
    loop {
        let candidate = format!("{REPORT}-{suffix}.txt");
        if !existing.contains(&candidate) && !existing.contains(&format!("{candidate}/")) {
            return Some(candidate);
        }
        suffix = suffix.checked_add(1)?;
    }
}

/// The names taken in one archive, compared without regard to case because archives are
/// unpacked on systems that do not tell `A.JPG` from `a.jpg`.
#[derive(Debug, Default)]
pub struct Names {
    taken: HashSet<String>,
}

impl Names {
    /// No name taken.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes `name`, or the first ` (2)`, ` (3)` … variant before its extension that is free, and
    /// returns what was taken.
    pub fn claim(&mut self, name: &str) -> String {
        let (stem, extension) = split(name);
        let mut candidate = name.to_owned();
        let mut number = 1_u64;
        while !self.taken.insert(candidate.to_lowercase()) {
            number = number.saturating_add(1);
            candidate = format!("{stem} ({number}){extension}");
        }
        candidate
    }

    /// The path for the report of what was left out, free of every name taken.
    #[must_use]
    pub fn report_path(&self) -> Option<String> {
        skipped_report_path(&self.taken)
    }
}

/// The name without its extension, and the extension with its dot. A leading dot (`.hidden`) is a
/// name, not an extension.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_names_are_numbered_before_the_extension() {
        let mut names = Names::new();
        assert_eq!(
            names.claim("2026-07-03_101500.jpg"),
            "2026-07-03_101500.jpg"
        );
        assert_eq!(
            names.claim("2026-07-03_101500.jpg"),
            "2026-07-03_101500 (2).jpg"
        );
        assert_eq!(
            names.claim("2026-07-03_101500.jpg"),
            "2026-07-03_101500 (3).jpg"
        );
        assert_eq!(names.claim("notes"), "notes");
        assert_eq!(names.claim("notes"), "notes (2)");
        assert_eq!(names.claim(".hidden"), ".hidden");
        assert_eq!(names.claim(".hidden"), ".hidden (2)");
    }

    #[test]
    fn numbering_ignores_case() {
        let mut names = Names::new();
        assert_eq!(names.claim("IMG_1.JPG"), "IMG_1.JPG");
        assert_eq!(names.claim("img_1.jpg"), "img_1 (2).jpg");
    }

    #[test]
    fn a_numbered_name_that_exists_is_skipped() {
        let mut names = Names::new();
        assert_eq!(names.claim("a (2).jpg"), "a (2).jpg");
        assert_eq!(names.claim("a.jpg"), "a.jpg");
        assert_eq!(names.claim("a.jpg"), "a (3).jpg");
    }

    #[test]
    fn the_report_never_takes_a_used_name() {
        let mut names = Names::new();
        assert_eq!(names.report_path().as_deref(), Some("_stube-skipped.txt"));
        names.claim("_stube-skipped.txt");
        assert_eq!(names.report_path().as_deref(), Some("_stube-skipped-1.txt"));
        names.claim("_STUBE-SKIPPED-1.TXT");
        assert_eq!(names.report_path().as_deref(), Some("_stube-skipped-2.txt"));
    }

    #[test]
    fn archive_report_avoids_existing_directory_name() {
        let existing = HashSet::from(["_stube-skipped.txt/".to_owned()]);
        assert_eq!(
            skipped_report_path(&existing),
            Some("_stube-skipped-1.txt".to_owned())
        );
    }
}
