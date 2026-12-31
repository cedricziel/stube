//! The texts of the pages in each language (the `interface-language` change, D2 and D3).
//!
//! Every language fills the same [`Texts`], so a missing translation does not compile. The
//! language is the choice of the signed-in account, or else comes from `Accept-Language`.

mod account;
mod apps;
mod de;
mod de_formal;
mod en;

use axum::http::{HeaderMap, header};

pub(super) use account::{Linking, Security, Setup};
pub(super) use apps::{Consent, DeviceSetup};
pub(super) use en::EN;

use crate::accounts::Language;

/// All texts of one language.
#[derive(Debug)]
pub(super) struct Texts {
    /// The BCP 47 tag of the language, for the `lang` attribute.
    pub(super) lang: &'static str,
    pub(super) common: Common,
    pub(super) household_refusal: HouseholdRefusal,
    pub(super) sign_in: SignIn,
    pub(super) invite: Invite,
    pub(super) recovery: Recovery,
    pub(super) passkey: Passkey,
    pub(super) proceed: Proceed,
    pub(super) device: Device,
    pub(super) security: Security,
    pub(super) setup: Setup,
    pub(super) linking: Linking,
    pub(super) consent: Consent,
    pub(super) device_setup: DeviceSetup,
    /// The BCP 47 tag, which tells du from Sie; `lang` is the one a page declares.
    pub(super) tag: &'static str,
}

/// The title and the explanation of a page that says one thing.
pub(super) type Message = (&'static str, &'static str);

/// The page that refuses an account without an active household.
#[derive(Debug)]
pub(super) struct HouseholdRefusal {
    pub(super) title: &'static str,
    pub(super) detail: &'static str,
    pub(super) return_to_app: &'static str,
}

/// What several pages say.
#[derive(Debug)]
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
#[derive(Debug)]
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
#[derive(Debug)]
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
    pub(super) qr_name: &'static str,
    pub(super) copy_key: &'static str,
    pub(super) key_copied: &'static str,
    pub(super) key_copy_failed: &'static str,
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
#[derive(Debug)]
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
#[derive(Debug)]
pub(super) struct Passkey {
    pub(super) not_added: &'static str,
    pub(super) refused: &'static str,
    pub(super) try_again: &'static str,
    pub(super) unavailable: &'static str,
}

/// The page on which a person confirms an app of Stube itself. The sentence around the
/// names is in pieces, because the names are set in bold.
#[derive(Debug)]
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

/// The pages on which a person allows a TV to sign in. The sentence around the names is
/// in pieces, because the names are set in bold.
#[derive(Debug)]
pub(super) struct Device {
    pub(super) title: &'static str,
    pub(super) intro: &'static str,
    pub(super) code: &'static str,
    pub(super) is_this_the_code: &'static str,
    pub(super) in_front_of_you: &'static str,
    pub(super) wrong_code: &'static str,
    pub(super) confirm: &'static str,
    pub(super) asks_with: &'static str,
    pub(super) as_account: &'static str,
    pub(super) in_household: &'static str,
    pub(super) sentence_end: &'static str,
    pub(super) it_may: &'static str,
    pub(super) photos: &'static str,
    pub(super) music: &'static str,
    pub(super) names: &'static str,
    pub(super) allow: &'static str,
    pub(super) refuse: &'static str,
    pub(super) allowed: Message,
    pub(super) refused: Message,
    pub(super) gone: Message,
    pub(super) no_household: Message,
}

tokio::task_local! {
    static CURRENT: &'static Texts;
}

/// The texts for the request being answered; English outside of one.
pub(super) fn current() -> &'static Texts {
    CURRENT.try_with(|texts| *texts).unwrap_or(&EN)
}

/// Runs `answer` with [`current`] in the language of `choice`, or else the one that
/// `headers` ask for.
pub(super) async fn answer_in<F: Future>(
    choice: Language,
    headers: &HeaderMap,
    answer: F,
) -> F::Output {
    let texts = match choice {
        Language::Device => asked_for(headers),
        Language::English => &EN,
        Language::German => &de::DE,
        Language::GermanFormal => &de_formal::DE_FORMAL,
    };
    CURRENT.scope(texts, answer).await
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

    /// The words of `texts`, without names of fields and marks.
    fn words(texts: &Texts) -> Vec<String> {
        let intro = (texts.invite.intro)("Zuhause", stube_sdk::Role::Member);
        let security = &texts.security;
        let called = [
            (security.new_account)(true),
            (security.new_account)(false),
            (security.recovering)(true),
            (security.recovering)(false),
            (texts.setup.what_it_does)(true),
            (texts.setup.what_it_does)(false),
        ];
        let lines = [
            (security.passkey_used)("1", Some("2")),
            (security.passkey_used)("1", None),
            (security.remove)("Key"),
            (security.linked_on)("1"),
            (security.unlink)("Kanidm"),
            (security.link)("Kanidm"),
        ];
        let not_linked = (texts.linking.not_linked)("alice", "Kanidm");
        format!("{texts:?} {intro} {called:?} {lines:?} {not_linked}")
            .split(|c: char| !c.is_alphabetic() && c != '_')
            .map(str::to_owned)
            .collect()
    }

    /// The page writes the names of the apps straight before this piece.
    #[test]
    fn the_words_after_the_names_of_own_lists_are_set_off() {
        for texts in [&EN, &de::DE, &de_formal::DE_FORMAL] {
            let after = texts.device_setup.own_lists.1;
            assert!(after.starts_with([' ', ',']), "{after}");
        }
    }

    #[test]
    fn formal_german_never_says_du() {
        const INFORMAL: [&str; 40] = [
            "du",
            "dich",
            "dir",
            "dein",
            "deine",
            "deinen",
            "deinem",
            "deiner",
            "bist",
            "hast",
            "kannst",
            "siehst",
            "meldest",
            "verlierst",
            "Bewahre",
            "Bitte",
            "Erlaube",
            "Erstelle",
            "Füge",
            "Gib",
            "gib",
            "hol",
            "Hol",
            "Lade",
            "Lege",
            "lege",
            "Mach",
            "mach",
            "Markiere",
            "melde",
            "Melde",
            "Nimm",
            "Öffne",
            "öffne",
            "Prüfe",
            "Richte",
            "Sichere",
            "Versuche",
            "versuche",
            "Wähle",
        ];
        let informal = |texts| {
            words(texts)
                .into_iter()
                .filter(|word| INFORMAL.contains(&word.as_str()))
                .collect::<Vec<_>>()
        };
        // The words are the ones that the texts with "du" use.
        assert!(informal(&de::DE).len() > 60);
        // "Zu viele Versuche" has the noun.
        assert_eq!(informal(&de_formal::DE_FORMAL), ["Versuche"]);
    }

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
