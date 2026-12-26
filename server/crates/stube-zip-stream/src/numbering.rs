//! Unique names inside one archive, and the name of the report of what was left out.

use std::collections::HashSet;
use std::fmt::Write as _;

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

    /// Takes `name` made [safe](safe_component), or the first ` (2)`, ` (3)` … variant before
    /// its extension that is free, and returns what was taken. Names that only become equal
    /// once made safe are numbered like any others.
    pub fn claim(&mut self, name: &str) -> String {
        let name = safe_component(name);
        let (stem, extension) = split(&name);
        let mut candidate = name.clone();
        let mut number = 1_u64;
        while !self.taken.insert(candidate.to_lowercase()) {
            number = number.saturating_add(1);
            candidate = format!("{stem} ({number}){extension}");
        }
        candidate
    }

    /// Takes the names of a Live Photo, its still `name` and its clip, which has the extension
    /// `clip_extension` (without the dot), under the first number for which both are free, so
    /// that the two always share one name: `IMG_1 (2).jpg` goes with `IMG_1 (2).mov`, never
    /// with `IMG_1.mov`. A clip whose name would equal its still's is named on its own.
    pub fn claim_pair(&mut self, name: &str, clip_extension: &str) -> (String, String) {
        let name = safe_component(name);
        let (stem, extension) = split(&name);
        let clip_extension = if clip_extension.is_empty() {
            String::new()
        } else {
            format!(".{}", escape(clip_extension))
        };
        if extension.to_lowercase() == clip_extension.to_lowercase() {
            let still = self.claim(&name);
            let (stem, _) = split(&still);
            let clip = self.claim(&format!("{stem}{clip_extension}"));
            return (still, clip);
        }
        let mut number = 1_u64;
        loop {
            let (still, clip) = if number == 1 {
                // `stem` may be all dots (`..jpg`), so the name is made safe like any other.
                (
                    name.clone(),
                    safe_component(&format!("{stem}{clip_extension}")),
                )
            } else {
                (
                    format!("{stem} ({number}){extension}"),
                    format!("{stem} ({number}){clip_extension}"),
                )
            };
            if !self.taken.contains(&still.to_lowercase())
                && !self.taken.contains(&clip.to_lowercase())
            {
                self.taken.insert(still.to_lowercase());
                self.taken.insert(clip.to_lowercase());
                return (still, clip);
            }
            number = number.saturating_add(1);
        }
    }

    /// The path for the report of what was left out, free of every name taken.
    #[must_use]
    pub fn report_path(&self) -> Option<String> {
        skipped_report_path(&self.taken)
    }
}

/// `name` as one path component that cannot leave the folder it is unpacked into: `/`, `\`
/// and control characters become `%XX` (as in Files' archives), `.` and `..` become `%2E` and
/// `%2E%2E`, and an empty name becomes `Photo`.
#[must_use]
pub fn safe_component(name: &str) -> String {
    match name {
        "" => "Photo".to_owned(),
        "." => "%2E".to_owned(),
        ".." => "%2E%2E".to_owned(),
        _ => escape(name),
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '/' | '\\') || character.is_control() {
            let mut buffer = [0_u8; 4];
            for byte in character.encode_utf8(&mut buffer).bytes() {
                let _ = write!(out, "%{byte:02X}");
            }
        } else {
            out.push(character);
        }
    }
    out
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
    fn a_pairs_clip_is_a_safe_component_too() {
        let mut names = Names::new();
        // The stem of `..jpg` is `.`, and of `...jpg` it is `..`: with no clip extension the
        // clip would be named `.` or `..`.
        assert_eq!(
            names.claim_pair("..jpg", ""),
            ("..jpg".to_owned(), "%2E".to_owned())
        );
        assert_eq!(
            names.claim_pair("...jpg", ""),
            ("...jpg".to_owned(), "%2E%2E".to_owned())
        );
    }

    #[test]
    fn a_numbered_name_is_never_a_dot_name() {
        let mut names = Names::new();
        assert_eq!(names.claim("..jpg"), "..jpg");
        assert_eq!(names.claim("..jpg"), ". (2).jpg");
        assert_eq!(names.claim("...jpg"), "...jpg");
        assert_eq!(names.claim("...jpg"), ".. (2).jpg");
    }

    #[test]
    fn a_pair_compares_extensions_the_way_names_are_compared() {
        let mut names = Names::new();
        // KELVIN SIGN lowercases to `k`: the still `a.K` and the clip `a.k` are one name.
        let (still, clip) = names.claim_pair("a.\u{212A}", "k");
        assert_ne!(still.to_lowercase(), clip.to_lowercase());
    }

    #[test]
    fn a_pair_takes_one_number_for_both_names() {
        let mut names = Names::new();
        assert_eq!(
            names.claim_pair("IMG_1.heic", "mov"),
            ("IMG_1.heic".to_owned(), "IMG_1.mov".to_owned())
        );
        // The clip name is taken, so the second still takes the number with its clip.
        assert_eq!(
            names.claim_pair("IMG_1.jpg", "mov"),
            ("IMG_1 (2).jpg".to_owned(), "IMG_1 (2).mov".to_owned())
        );
        // A taken still name moves the clip too, and case does not matter.
        assert_eq!(names.claim("IMG_2.JPG"), "IMG_2.JPG");
        assert_eq!(
            names.claim_pair("img_2.jpg", "MOV"),
            ("img_2 (2).jpg".to_owned(), "img_2 (2).MOV".to_owned())
        );
        // A later single claim sees both numbers taken.
        assert_eq!(names.claim("IMG_1 (2).mov"), "IMG_1 (2) (2).mov");
    }

    #[test]
    fn a_pair_that_would_share_one_name_is_named_on_its_own() {
        let mut names = Names::new();
        assert_eq!(
            names.claim_pair("a.mov", "mov"),
            ("a.mov".to_owned(), "a (2).mov".to_owned())
        );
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

    #[test]
    fn a_name_is_one_safe_component() {
        let mut names = Names::new();
        assert_eq!(names.claim("..\\..\\x.jpg"), "..%5C..%5Cx.jpg");
        assert_eq!(names.claim("a/b.jpg"), "a%2Fb.jpg");
        assert_eq!(names.claim("../x.jpg"), "..%2Fx.jpg");
        assert_eq!(names.claim("tab\there\u{85}.jpg"), "tab%09here%C2%85.jpg");
        assert_eq!(names.claim(".."), "%2E%2E");
        assert_eq!(names.claim("."), "%2E");
        assert_eq!(names.claim(""), "Photo");
        assert_eq!(names.claim(""), "Photo (2)");
    }

    #[test]
    fn names_that_become_equal_once_safe_are_numbered() {
        let mut names = Names::new();
        assert_eq!(names.claim("a/b.jpg"), "a%2Fb.jpg");
        assert_eq!(names.claim("a%2Fb.jpg"), "a%2Fb (2).jpg");
        assert_eq!(names.claim("a\\b.jpg"), "a%5Cb.jpg");
        assert_eq!(names.claim("a%5Cb.JPG"), "a%5Cb (2).JPG");
    }

    #[test]
    fn a_pair_is_safe_too() {
        let mut names = Names::new();
        assert_eq!(
            names.claim_pair("x/y.jpg", "mo/v"),
            ("x%2Fy.jpg".to_owned(), "x%2Fy.mo%2Fv".to_owned())
        );
        assert_eq!(
            names.claim_pair("..", "mov"),
            ("%2E%2E".to_owned(), "%2E%2E.mov".to_owned())
        );
    }
}
