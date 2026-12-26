//! Whether a query is a misspelling of a title, word by word.
//!
//! Trigram similarity finds the titles worth looking at; this decides. Two titles that merely
//! start alike (`März 2026`, `Marienplatz 2026.jpg`) are similar to a trigram index and are not
//! a slip of the keyboard.

/// The most letters a word of `length` letters may differ by and still be a misspelling:
/// none below six letters, one at six and seven, two from eight.
fn slips_allowed(length: usize) -> usize {
    match length {
        0..=5 => 0,
        6..=7 => 1,
        _ => 2,
    }
}

/// The edits (insert, delete, change one letter, swap two neighbours) between `a` and `b`,
/// or more than `limit` when it is not within the limit.
fn edits(a: &[char], b: &[char], limit: usize) -> usize {
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let width = b.len() + 1;
    let mut table = vec![0_usize; (a.len() + 1) * width];
    for (j, cell) in table.iter_mut().take(width).enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        table[i * width] = i;
        for j in 1..width {
            let change = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[(i - 1) * width + j] + 1)
                .min(table[i * width + j - 1] + 1)
                .min(table[(i - 1) * width + j - 1] + change);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[(i - 2) * width + j - 2] + 1);
            }
            table[i * width + j] = best;
        }
    }
    table[a.len() * width + b.len()]
}

/// Whether `word` is `title_word` with a slip: the same first letter, no digit in either, and
/// as few edits as the length of `word` allows.
fn is_slip(word: &str, title_word: &str) -> bool {
    let (word, title_word): (Vec<char>, Vec<char>) =
        (word.chars().collect(), title_word.chars().collect());
    let allowed = slips_allowed(word.len());
    allowed > 0
        && word.first() == title_word.first()
        && !word.iter().chain(&title_word).any(char::is_ascii_digit)
        && edits(&word, &title_word, allowed) <= allowed
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// Whether some query word could be a misspelling at all: one of six letters or more with no
/// digit. A query without one need not be looked up.
pub(crate) fn could_slip(query: &str) -> bool {
    words(query)
        .any(|word| slips_allowed(word.chars().count()) > 0 && !word.contains(char::is_numeric))
}

/// Whether the folded `query` is a misspelling of the folded `title`: every query word is a
/// word of the title or a slip of one, and at least one is a slip (else the word search had
/// found the title).
pub(crate) fn is_misspelling(query: &str, title: &str) -> bool {
    let title: Vec<&str> = words(title).collect();
    let mut slipped = false;
    for word in words(query) {
        if title.contains(&word) {
            continue;
        }
        if !title.iter().any(|candidate| is_slip(word, candidate)) {
            return false;
        }
        slipped = true;
    }
    slipped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn edits_count_a_change_an_insertion_a_deletion_and_a_swap_as_one() {
        for (a, b, expected) in [
            ("mietvertrag", "mietvertrag", 0),
            ("mietvertag", "mietvertrag", 1),
            ("mietvertrag", "mietvertag", 1),
            ("mietvertrag", "mietvertrog", 1),
            ("mitevertrag", "mietvertrag", 1),
            ("kinder", "kindle", 2),
            ("schule", "schulden", 2),
            ("", "ab", 2),
        ] {
            assert_eq!(edits(&chars(a), &chars(b), 3), expected, "{a} {b}");
        }
        assert!(edits(&chars("a"), &chars("abcdef"), 2) > 2);
    }

    #[test]
    fn a_slip_needs_a_long_enough_word_the_same_first_letter_and_no_digit() {
        for (word, title_word, slip) in [
            ("rechnug", "rechnung", true),
            ("mietvertag", "mietvertrag", true),
            ("mietvertag", "mietvertrog", true),
            ("kuendigng", "kuendigung", true),
            // Two edits: only from eight letters.
            ("rechnug", "rechnungen", false),
            ("mietvertg", "mietvertrag", true),
            ("mietvrtg", "mietvertrag", false),
            // Five letters and fewer must be equal.
            ("marz", "marienplatz", false),
            ("rom", "romantik", false),
            ("strom", "strand", false),
            // The first letter must be the same.
            ("echnung", "rechnung", false),
            ("kinder", "kindle", false),
            ("schule", "schulden", false),
            ("mietver", "mietspiegel", false),
            ("2026a", "2026b", false),
        ] {
            assert_eq!(is_slip(word, title_word), slip, "{word} {title_word}");
        }
    }

    #[test]
    fn every_query_word_must_be_in_the_title_and_one_of_them_slipped() {
        for (query, title, yes) in [
            ("mietvertag", "mietvertrag pdf", true),
            ("mitevertrag", "mietvertrag pdf", true),
            ("rechnug", "rechnung pdf", true),
            ("mueller rechnug", "mueller rechnung pdf", true),
            ("rechnug 2026", "rechnung 2026 pdf", true),
            ("rechnug 2026", "rechnung 2025 pdf", false),
            ("rechnug mueller", "rechnung pdf", false),
            // The word search finds an exact word itself.
            ("rechnung", "rechnung pdf", false),
            ("marz 2026", "marienplatz 2026 jpg", false),
            ("marz 2026", "rechnung 2026 pdf", false),
            ("rom 2025", "romantik 2025 pdf", false),
            ("strom 2026", "strand 2026 jpg", false),
            ("mietver", "mietspiegel pdf", false),
            ("kinder", "kindle pdf", false),
            ("schule", "schulden pdf", false),
        ] {
            assert_eq!(is_misspelling(query, title), yes, "{query} ~ {title}");
        }
    }

    #[test]
    fn a_query_of_short_words_and_numbers_need_not_be_looked_up() {
        assert!(could_slip("Mietvertag"));
        assert!(could_slip("März Rechnug"));
        assert!(!could_slip("März 2026"));
        assert!(!could_slip("rom 2025"));
        assert!(!could_slip("2026-07-12"));
    }
}
