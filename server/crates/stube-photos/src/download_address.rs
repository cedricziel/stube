//! The address of a download (photo-downloads, design D1): a random token kept in memory
//! with who asked and what for. It grants nothing by itself, since every photo is checked
//! as its bytes are read, so it lives for a minute and is not used up by being opened.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use stube_sdk::HouseholdId;
use uuid::Uuid;

/// How long an address can start a download after it was made.
const LIFETIME: Duration = Duration::from_secs(60);
/// How many addresses one account keeps; the oldest goes first.
const PER_ACCOUNT: usize = 8;

/// What a download is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Selection {
    /// Photos in the order they were asked for.
    Assets(Vec<Uuid>),
    /// An album, as it shows the person who asked when the stream starts.
    Album(Uuid),
}

/// What an address stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Grant {
    pub(crate) household: HouseholdId,
    pub(crate) selection: Selection,
    /// The name of the ZIP, made when the address was.
    pub(crate) name: String,
}

/// Who an address belongs to: the account and the login session that asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Holder {
    pub(crate) account: Uuid,
    pub(crate) session: Option<Uuid>,
}

struct Kept {
    holder: Holder,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "read by `open`, which the download route of the next change calls"
        )
    )]
    grant: Grant,
    made: Instant,
}

/// The addresses of one server process; a restart loses them all.
#[derive(Default)]
pub(crate) struct Addresses {
    kept: Mutex<HashMap<String, Kept>>,
}

impl Addresses {
    /// The addresses of this process.
    pub(crate) fn shared() -> &'static Addresses {
        static SHARED: LazyLock<Addresses> = LazyLock::new(Addresses::default);
        &SHARED
    }

    /// A new address for `holder`. Expired ones are dropped and, when the account has
    /// [`PER_ACCOUNT`], the oldest of them too.
    pub(crate) fn make(
        &self,
        holder: Holder,
        grant: Grant,
        now: Instant,
    ) -> Result<String, getrandom::Error> {
        let mut bytes = [0_u8; 32];
        getrandom::fill(&mut bytes)?;
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|_, entry| now.saturating_duration_since(entry.made) < LIFETIME);
        let mut own: Vec<_> = kept
            .iter()
            .filter(|(_, entry)| entry.holder.account == holder.account)
            .map(|(token, entry)| (entry.made, token.clone()))
            .collect();
        own.sort();
        let surplus = (own.len() + 1).saturating_sub(PER_ACCOUNT);
        for (_, oldest) in own.into_iter().take(surplus) {
            kept.remove(&oldest);
        }
        kept.insert(
            token.clone(),
            Kept {
                holder,
                grant,
                made: now,
            },
        );
        Ok(token)
    }

    /// What `token` stands for, if it is `holder`'s and not older than a minute. Opening it
    /// does not use it up: some browsers ask twice. An unknown, late or foreign token all
    /// answer `None`, and a foreign one stays valid for its holder.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the download route of the next change opens addresses"
        )
    )]
    pub(crate) fn open(&self, token: &str, holder: Holder, now: Instant) -> Option<Grant> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = kept.get(token)?;
        (entry.holder == holder && now.saturating_duration_since(entry.made) < LIFETIME)
            .then(|| entry.grant.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder(account: u128, session: u128) -> Holder {
        Holder {
            account: Uuid::from_u128(account),
            session: Some(Uuid::from_u128(session)),
        }
    }

    fn grant(name: &str) -> Grant {
        Grant {
            household: HouseholdId::from_uuid(Uuid::from_u128(
                0x0190_aa00_0000_7000_8000_0000_0000_0001,
            ))
            .unwrap(),
            selection: Selection::Assets(vec![Uuid::from_u128(7)]),
            name: name.to_owned(),
        }
    }

    #[test]
    fn a_token_works_more_than_once() {
        let (addresses, start) = (Addresses::default(), Instant::now());
        let me = holder(1, 1);
        let token = addresses.make(me, grant("a.zip"), start).unwrap();

        let later = start + Duration::from_secs(30);
        assert_eq!(addresses.open(&token, me, later), Some(grant("a.zip")));
        assert_eq!(addresses.open(&token, me, later), Some(grant("a.zip")));
        assert_eq!(token.len(), 43, "32 bytes in base64url without padding");
    }

    #[test]
    fn a_token_expires_after_a_minute() {
        let (addresses, start) = (Addresses::default(), Instant::now());
        let me = holder(1, 1);
        let token = addresses.make(me, grant("a.zip"), start).unwrap();

        let last_second = start + Duration::from_millis(59_999);
        assert!(addresses.open(&token, me, last_second).is_some());
        assert!(addresses.open(&token, me, start + LIFETIME).is_none());
    }

    #[test]
    fn a_running_download_outlives_the_deadline() {
        // The grant is cloned out when a stream starts, so what a stream holds does not
        // depend on the store: the address going stale leaves it alone.
        let (addresses, start) = (Addresses::default(), Instant::now());
        let me = holder(1, 1);
        let token = addresses.make(me, grant("a.zip"), start).unwrap();
        let running = addresses
            .open(&token, me, start + Duration::from_secs(59))
            .unwrap();

        let after = start + Duration::from_secs(61);
        assert!(addresses.open(&token, me, after).is_none());
        assert_eq!(running, grant("a.zip"));
    }

    #[test]
    fn another_session_gets_nothing() {
        let (addresses, start) = (Addresses::default(), Instant::now());
        let me = holder(1, 1);
        let token = addresses.make(me, grant("a.zip"), start).unwrap();

        assert!(
            addresses.open(&token, holder(1, 2), start).is_none(),
            "other session"
        );
        assert!(
            addresses.open(&token, holder(2, 1), start).is_none(),
            "other account"
        );
        let no_session = Holder {
            session: None,
            ..me
        };
        assert!(addresses.open(&token, no_session, start).is_none());
        assert!(addresses.open("unknown", me, start).is_none());
        assert!(
            addresses.open(&token, me, start).is_some(),
            "still valid for its holder"
        );
    }

    #[test]
    fn the_ninth_token_drops_the_oldest() {
        let (addresses, start) = (Addresses::default(), Instant::now());
        let me = holder(1, 1);
        let tokens: Vec<_> = (0..=PER_ACCOUNT)
            .map(|at| {
                let when = start + Duration::from_millis(at as u64);
                addresses.make(me, grant("a.zip"), when).unwrap()
            })
            .collect();
        let other = addresses.make(holder(2, 1), grant("b.zip"), start).unwrap();

        let now = start + Duration::from_secs(1);
        assert!(
            addresses.open(&tokens[0], me, now).is_none(),
            "the oldest went"
        );
        assert!(
            tokens[1..]
                .iter()
                .all(|token| addresses.open(token, me, now).is_some())
        );
        assert!(
            addresses.open(&other, holder(2, 1), now).is_some(),
            "another account is not touched"
        );
    }

    #[test]
    fn a_restart_forgets_every_token() {
        let start = Instant::now();
        let me = holder(1, 1);
        let before = Addresses::default();
        let token = before.make(me, grant("a.zip"), start).unwrap();

        let after = Addresses::default();
        assert!(after.open(&token, me, start).is_none());
    }
}
