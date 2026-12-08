//! Which PostgreSQL text search configuration a document is indexed with
//! (search-and-activity D3.3).

/// The built-in configurations a BCP 47 primary subtag maps to. A tag outside this set
/// is indexed with the household's language.
const BUILT_IN: [(&str, &str); 17] = [
    ("da", "danish"),
    ("de", "german"),
    ("en", "english"),
    ("es", "spanish"),
    ("fi", "finnish"),
    ("fr", "french"),
    ("hu", "hungarian"),
    ("it", "italian"),
    ("nl", "dutch"),
    ("nb", "norwegian"),
    ("nn", "norwegian"),
    ("no", "norwegian"),
    ("pt", "portuguese"),
    ("ro", "romanian"),
    ("ru", "russian"),
    ("sv", "swedish"),
    ("tr", "turkish"),
];

/// The configurations a household may choose, `simple` (the default) first: the distinct
/// built-in targets plus `simple`, which discovery advertises (D8).
pub const LANGUAGES: [&str; 16] = [
    "simple",
    "danish",
    "dutch",
    "english",
    "finnish",
    "french",
    "german",
    "hungarian",
    "italian",
    "norwegian",
    "portuguese",
    "romanian",
    "russian",
    "spanish",
    "swedish",
    "turkish",
];

/// The advertised configuration `language` names, or `None` when Stube does not support
/// it. The names are the PostgreSQL configurations, not BCP 47 tags: a settings write
/// takes `german`, while a document declares `de`.
#[must_use]
pub fn parse(language: &str) -> Option<&'static str> {
    LANGUAGES.iter().copied().find(|known| *known == language)
}

/// The configuration `tag` maps to, or `household` when it is absent or unsupported.
///
/// `household` is already a configuration name (`simple`, `english`, …).
#[must_use]
pub fn configuration(tag: Option<&str>, household: &str) -> String {
    let Some(primary) = tag.and_then(primary_subtag) else {
        return household.to_owned();
    };
    BUILT_IN
        .iter()
        .find(|(subtag, _)| *subtag == primary)
        .map_or_else(
            || household.to_owned(),
            |(_, configuration)| (*configuration).to_owned(),
        )
}

/// The lowercase primary subtag of a BCP 47 tag: `de-DE` and `de_DE` give `de`.
fn primary_subtag(tag: &str) -> Option<String> {
    tag.split(['-', '_'])
        .next()
        .filter(|subtag| !subtag.is_empty())
        .map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_bcp47_primary_subtag() {
        assert_eq!(configuration(Some("de-DE"), "english"), "german");
        assert_eq!(configuration(Some("de_CH"), "simple"), "german");
        assert_eq!(configuration(Some("pt-BR"), "simple"), "portuguese");
        assert_eq!(configuration(Some("nb-NO"), "simple"), "norwegian");
        assert_eq!(configuration(Some("sv"), "simple"), "swedish");
        assert_eq!(configuration(Some("tr-TR"), "simple"), "turkish");
    }

    #[test]
    fn advertises_every_built_in_configuration_and_refuses_the_rest() {
        for (_, configuration) in BUILT_IN {
            assert_eq!(parse(configuration), Some(configuration), "{configuration}");
        }
        assert_eq!(parse("simple"), Some("simple"));
        for bad in ["", "klingon", "German", "de"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn unsupported_or_missing_tags_use_the_household_language() {
        assert_eq!(configuration(Some("tlh"), "english"), "english");
        assert_eq!(configuration(None, "simple"), "simple");
        assert_eq!(configuration(Some(""), "german"), "german");
    }
}
