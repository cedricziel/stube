//! The texts of the pages in each language (the `interface-language` change, D2 and D3).
//!
//! Every language fills the same [`Texts`], so a missing translation does not compile. The
//! language comes from `Accept-Language`: these pages run before there is an account to ask.

mod de;
mod en;

use axum::http::{HeaderMap, header};

pub(super) use en::EN;

/// All texts of one language.
pub(super) struct Texts {
    /// The BCP 47 tag of the language, for the `lang` attribute.
    pub(super) lang: &'static str,
    pub(super) common: Common,
    pub(super) sign_in: SignIn,
    pub(super) invite: Invite,
    pub(super) recovery: Recovery,
    pub(super) passkey: Passkey,
    pub(super) proceed: Proceed,
}

/// The title and the explanation of a page that says one thing.
pub(super) type Message = (&'static str, &'static str);

/// What several pages say.
pub(super) struct Common {
    pub(super) sign_in: &'static str,
    pub(super) proceed: &'static str,
    pub(super) username: &'static str,
    pub(super) code: &'static str,
    pub(super) open_stube: &'static str,
    pub(super) not_found: Message,
    pub(super) not_allowed: Message,
    pub(super) unavailable: Message,
    pub(super) too_many_attempts: Message,
    pub(super) refused: &'static str,
    pub(super) foreign_form: &'static str,
    pub(super) unreadable_form: &'static str,
    pub(super) expired_form: &'static str,
}

/// Signing in, with every way there is, and getting back into an account.
pub(super) struct SignIn {
    pub(super) with_provider: fn(provider: &str) -> String,
    pub(super) intro: &'static str,
    pub(super) intro_passkey: &'static str,
    pub(super) with_passkey: &'static str,
    pub(super) to_password: &'static str,
    pub(super) to_recovery: &'static str,
    pub(super) other_ways: &'static str,
    pub(super) failed: &'static str,
    pub(super) password_title: &'static str,
    pub(super) password_intro: &'static str,
    pub(super) password: &'static str,
    pub(super) recovery_intro: &'static str,
    pub(super) recovery_code: &'static str,
    pub(super) no_code: &'static str,
    pub(super) link_title: &'static str,
    pub(super) link_intro: &'static str,
    pub(super) link_effect: &'static str,
    pub(super) passkey_unavailable: &'static str,
    pub(super) passkey_off: &'static str,
    pub(super) passkey_not_used: &'static str,
    pub(super) passkey_failed: &'static str,
    pub(super) provider_not_opened: &'static str,
    pub(super) provider_failed: &'static str,
    pub(super) provider_not_fresh: &'static str,
    pub(super) provider_unreachable: &'static str,
    pub(super) link_gone: Message,
}

/// The invitation page and its answers.
pub(super) struct Invite {
    pub(super) join: fn(household: &str) -> String,
    pub(super) intro: fn(household: &str, role: stube_sdk::Role) -> String,
    pub(super) have_account: &'static str,
    pub(super) what_next: &'static str,
    pub(super) step_name: &'static str,
    pub(super) step_passkey: &'static str,
    pub(super) step_password: &'static str,
    pub(super) step_codes: &'static str,
    pub(super) create_account: &'static str,
    pub(super) once_passkey: &'static str,
    pub(super) once_password: &'static str,
    pub(super) your_name: &'static str,
    pub(super) with_passkey: &'static str,
    pub(super) or_password: &'static str,
    pub(super) add_key: &'static str,
    pub(super) key: &'static str,
    pub(super) open_authenticator: &'static str,
    pub(super) password: &'static str,
    pub(super) with_password: &'static str,
    pub(super) joined: Message,
    pub(super) invalid: Message,
    pub(super) already_member: Message,
    pub(super) may_not_join: Message,
    pub(super) username_taken: &'static str,
    pub(super) username_invalid: &'static str,
    pub(super) name_invalid: &'static str,
    pub(super) page_outdated: &'static str,
    pub(super) no_method: &'static str,
    pub(super) key_expired: &'static str,
    pub(super) password_short: &'static str,
    pub(super) password_long: &'static str,
    pub(super) code_wrong: &'static str,
    pub(super) passkey_in_use: &'static str,
    pub(super) sign_in_again: &'static str,
}

/// The pages that offer and show recovery codes.
pub(super) struct Recovery {
    pub(super) offer_title: &'static str,
    pub(super) offer_intro: &'static str,
    pub(super) show: &'static str,
    pub(super) later: &'static str,
    pub(super) title: &'static str,
    pub(super) heading: &'static str,
    pub(super) intro: &'static str,
    pub(super) intro_replaced: &'static str,
    pub(super) copy: &'static str,
    pub(super) copied: &'static str,
    pub(super) copy_failed: &'static str,
    pub(super) download: &'static str,
    pub(super) saved: &'static str,
}

/// What can go wrong while a passkey is added, in the page's script and in its answers.
pub(super) struct Passkey {
    pub(super) not_added: &'static str,
    pub(super) refused: &'static str,
    pub(super) try_again: &'static str,
    pub(super) unavailable: &'static str,
}

/// The page on which a person confirms an app of Stube itself. The sentence around the
/// names is in pieces, because the names are set in bold.
pub(super) struct Proceed {
    pub(super) title: &'static str,
    pub(super) heading: fn(name: &str) -> String,
    pub(super) signs_in_as: &'static str,
    pub(super) in_household: &'static str,
    pub(super) in_chosen_household: &'static str,
    pub(super) sentence_end: &'static str,
    pub(super) household: &'static str,
    pub(super) allow: &'static str,
    pub(super) cancel: &'static str,
    pub(super) other_account: &'static str,
}

tokio::task_local! {
    static CURRENT: &'static Texts;
}

/// The texts for the request being answered; English outside of one.
pub(super) fn current() -> &'static Texts {
    CURRENT.try_with(|texts| *texts).unwrap_or(&EN)
}

/// Runs `answer` with [`current`] in the language that `headers` ask for.
pub(super) async fn answer_in<F: Future>(headers: &HeaderMap, answer: F) -> F::Output {
    CURRENT.scope(asked_for(headers), answer).await
}

/// RFC 4647 lookup in `Accept-Language`: the most wanted range whose language there is.
/// Every language here is a bare subtag, so shortening a range ends at its first one.
fn asked_for(headers: &HeaderMap) -> &'static Texts {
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
            let language = tag.split('-').next()?;
            [&EN, &de::DE]
                .into_iter()
                .find(|texts| texts.lang.eq_ignore_ascii_case(language))
        })
        .unwrap_or(&EN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_lookup_prefers_the_closest_match() {
        for (asked, expected) in [
            (vec![], "en"),
            (vec!["de"], "de"),
            (vec!["de-AT, en;q=0.8"], "de"),
            (vec!["DE-ch"], "de"),
            (vec!["en;q=0.5, de;q=0.9"], "de"),
            (vec!["fr, de;q=0.7, en;q=0.3"], "de"),
            (vec!["fr", "de"], "de"),
            (vec!["en-GB, de"], "en"),
            (vec!["de;q=0, en"], "en"),
            (vec!["fr"], "en"),
            (vec!["*"], "en"),
            (vec!["den"], "en"),
            (vec!["de;q=much, ;;, "], "en"),
        ] {
            let mut headers = HeaderMap::new();
            for value in &asked {
                headers.append(header::ACCEPT_LANGUAGE, value.parse().expect("a header"));
            }
            assert_eq!(asked_for(&headers).lang, expected, "{asked:?}");
        }
    }
}
