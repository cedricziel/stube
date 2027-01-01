//! The language that the reader of an answer wants, for the few words a server writes itself.

use http::{HeaderMap, HeaderName, header};

use crate::{AccountId, BoxFuture, Principal, Problem};

/// A language that Stube's own words exist in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Language {
    /// English.
    #[default]
    English,
    /// German with "du".
    German,
    /// German with "Sie".
    GermanFormal,
}

impl Language {
    const ALL: [Self; 3] = [Self::English, Self::German, Self::GermanFormal];

    /// The BCP 47 tag, as [`Sentence::in_language`](crate::notify::Sentence::in_language)
    /// takes it.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
            Self::GermanFormal => "de-x-formal",
        }
    }

    /// The language with exactly this tag.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.tag().eq_ignore_ascii_case(tag))
    }

    /// Whether it is German, for words that address nobody.
    #[must_use]
    pub const fn is_german(self) -> bool {
        matches!(self, Self::German | Self::GermanFormal)
    }

    /// RFC 4647 lookup in `Accept-Language`: the most wanted range whose language there is,
    /// else English.
    #[must_use]
    pub fn asked_for(headers: &HeaderMap) -> Self {
        let mut ranges: Vec<(f32, &str)> = headers
            .get_all(header::ACCEPT_LANGUAGE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .filter_map(|range| {
                let (tag, weight) = match range.split_once(';') {
                    None => (range, 1.0),
                    Some((tag, weight)) => (tag, weight.trim().strip_prefix("q=")?.parse().ok()?),
                };
                (weight > 0.0).then_some((weight, tag.trim()))
            })
            .collect();
        // Stable, so that equal weights keep the order of the header.
        ranges.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranges
            .iter()
            .find_map(|(_, tag)| {
                Self::from_tag(tag).or_else(|| Self::from_tag(tag.split('-').next()?))
            })
            .unwrap_or_default()
    }
}

/// What people chose for their accounts. The host serves it to every module, which reads it
/// through [`ModuleCtx::reader_language`](crate::ModuleCtx::reader_language).
///
/// The WIT mapping is `reader-language` in `wit/language.wit`.
pub trait Languages: Send + Sync {
    /// The language that `account` chose; `None` follows each device.
    fn chosen(&self, account: AccountId) -> BoxFuture<'_, Result<Option<Language>, Problem>>;
}

/// The language of the reader `principal`: the choice of the account, else the one that the
/// headers `asked` want most, else English. It never fails: an answer in another language is
/// better than none, and the service logs the cause.
pub async fn of_reader(
    languages: &dyn Languages,
    principal: &Principal,
    asked: &HeaderMap,
) -> Language {
    let chosen = match principal.account_id() {
        Some(account) => languages.chosen(account).await.unwrap_or_default(),
        None => None,
    };
    chosen.unwrap_or_else(|| Language::asked_for(asked))
}

/// The header of an answer whose words differ by the language a request asks for.
pub type VaryByLanguage = [(HeaderName, &'static str); 1];
/// See [`VaryByLanguage`].
pub const VARY_BY_LANGUAGE: VaryByLanguage = [(header::VARY, "accept-language")];

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    #[test]
    fn a_header_names_the_language_that_is_wanted_most() {
        for (asked, language) in [
            (vec![], Language::English),
            (vec!["fr"], Language::English),
            (vec!["de"], Language::German),
            (vec!["de-AT, en;q=0.5"], Language::German),
            (vec!["DE-X-Formal"], Language::GermanFormal),
            (vec!["en;q=0.5, de;q=0.9"], Language::German),
            (vec!["de;q=0, en"], Language::English),
            (vec!["fr", "de;q=0.1"], Language::German),
            (vec!["de;q=high"], Language::English),
        ] {
            let mut headers = HeaderMap::new();
            for value in &asked {
                headers.append(header::ACCEPT_LANGUAGE, HeaderValue::from_static(value));
            }
            assert_eq!(Language::asked_for(&headers), language, "{asked:?}");
        }
    }

    #[test]
    fn a_tag_and_its_language_belong_together() {
        for language in Language::ALL {
            assert_eq!(Language::from_tag(language.tag()), Some(language));
            assert_eq!(language.is_german(), language != Language::English);
        }
        assert_eq!(Language::from_tag("de-AT"), None);
    }
}
