//! The last word of a query as a prefix (search-prefix-last-word).

/// The query split at its last word, which is searched as a prefix as well as a whole
/// word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prefix {
    /// Everything before the word, as typed.
    pub(crate) rest: String,
    /// The word: letters and digits only, so it can go into a `tsquery` as it is.
    pub(crate) word: String,
}

/// The fewest characters a prefix has, and the most; a longer word is not a fragment.
const MIN_CHARS: usize = 3;
const MAX_CHARS: usize = 64;

/// Splits `query` as typed at its last word, or `None` where nobody is typing a word: the
/// query ends with a space, a closing quote or punctuation, the word is inside an open
/// quote, is excluded (`-word`), follows `or`, or has fewer than three characters.
pub(crate) fn parse(query: &str) -> Option<Prefix> {
    if query.ends_with(char::is_whitespace) || query.matches('"').count() % 2 == 1 {
        return None;
    }
    let term_start = query.rfind(char::is_whitespace).map_or(0, |at| {
        at + query[at..].chars().next().map_or(1, char::len_utf8)
    });
    let term = &query[term_start..];
    if term.starts_with('-') {
        return None;
    }
    let word_start = term
        .char_indices()
        .rev()
        .take_while(|(_, character)| character.is_alphanumeric())
        .last()?
        .0;
    let word = &term[word_start..];
    if !(MIN_CHARS..=MAX_CHARS).contains(&word.chars().count()) {
        return None;
    }
    let rest = &query[..term_start + word_start];
    let after_or = word_start == 0
        && rest
            .split_whitespace()
            .next_back()
            .is_some_and(|previous| previous.eq_ignore_ascii_case("or"));
    if after_or {
        return None;
    }
    Some(Prefix {
        rest: rest.to_owned(),
        word: word.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(query: &str) -> Option<(&str, &str)> {
        parse(query).map(|prefix| {
            let rest = &query[..prefix.rest.len()];
            assert_eq!(rest, prefix.rest);
            assert_eq!(&query[prefix.rest.len()..], prefix.word);
            (rest, &query[prefix.rest.len()..])
        })
    }

    #[test]
    fn the_last_word_is_a_prefix_from_three_characters() {
        for (query, expected) in [
            ("mietver", ("", "mietver")),
            ("Mietver", ("", "Mietver")),
            ("mie", ("", "mie")),
            ("foo mietver", ("foo ", "mietver")),
            ("Mietvertrag.txt", ("Mietvertrag.", "txt")),
            ("steuer_2026-fin", ("steuer_2026-", "fin")),
            ("foo&mie", ("foo&", "mie")),
            ("\"foo bar\" mie", ("\"foo bar\" ", "mie")),
            ("😀miet", ("😀", "miet")),
            ("größ", ("", "größ")),
            ("202", ("", "202")),
        ] {
            assert_eq!(split(query), Some(expected), "{query:?}");
        }
    }

    #[test]
    fn no_prefix_where_the_person_is_not_typing_a_word() {
        for query in [
            "",
            "   ",
            "m",
            "mi",
            "20",
            "mietver ",
            "mietver\t",
            "\"mietver\"",
            "\"foo mietver",
            "-miet",
            "foo -miet",
            "-\"miet",
            "foo or mie",
            "foo OR mie",
            "miet.",
            "miet😀",
            "miet'",
            "miet\\",
            "foo:*",
            "!!!",
            "'",
            "-",
            "mie:*",
            "a<->b",
        ] {
            assert_eq!(parse(query), None, "{query:?}");
        }
        assert_eq!(parse(&"a".repeat(65)), None);
        assert!(parse(&"a".repeat(64)).is_some());
    }
}
