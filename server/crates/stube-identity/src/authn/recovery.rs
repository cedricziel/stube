//! Recovery codes (the `authentication` spec): ten single-use codes of 12
//! Crockford base32 characters (60 random bits each). A new set replaces the
//! old one. Codes are stored only as HMAC-SHA-256 tags under a key derived
//! from the master key per account (design.md §8), so a database copy
//! without the key file gives nothing to search against.

use std::sync::Arc;

use stube_db::{Db, DbError};
use stube_sdk::AccountId;
use stube_sdk::sealer::Sealer;
use zeroize::Zeroizing;

use crate::crypto::{RandomError, fill_random};

/// `Sealer::derive` purpose of the tag key; the context is the account ID.
pub const MAC_PURPOSE: &str = "identity/recovery-code/v1";
/// Codes per set.
pub const CODES_PER_SET: usize = 10;
/// Characters per code.
pub const CODE_LEN: usize = 12;
/// Crockford's base32 alphabet: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Generating or checking recovery codes failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RecoveryError {
    /// The account does not exist, is disabled or is no person.
    #[error("no such account")]
    NotFound,
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for RecoveryError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// A fresh code: 60 random bits as 12 base32 characters.
fn generate_code() -> Result<Zeroizing<String>, RandomError> {
    let mut bytes = Zeroizing::new([0u8; 8]);
    fill_random(bytes.as_mut_slice())?;
    let bits = Zeroizing::new(u64::from_be_bytes(*bytes) >> 4);
    Ok(Zeroizing::new(
        (0..CODE_LEN)
            .rev()
            .map(|i| char::from(ALPHABET[usize::try_from((*bits >> (5 * i)) & 0x1f).unwrap_or(0)]))
            .collect(),
    ))
}

/// A code as shown to its owner: `XXXX-XXXX-XXXX`; [`normalize`] reads it
/// back.
#[must_use]
pub fn display(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    chars
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// The canonical form of a typed code: separators (`-`, any whitespace) dropped,
/// upper case, `I`/`L` read as `1` and `O` as `0`. `None` unless 12
/// alphabet characters remain.
#[must_use]
pub fn normalize(input: &str) -> Option<Zeroizing<String>> {
    let code: Zeroizing<String> = Zeroizing::new(
        input
            .chars()
            .filter(|c| *c != '-' && !c.is_whitespace())
            .map(|c| match c.to_ascii_uppercase() {
                'I' | 'L' => '1',
                'O' => '0',
                c => c,
            })
            .collect(),
    );
    (code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

/// Recovery codes of accounts.
#[derive(Clone)]
pub struct RecoveryCodes {
    db: Db,
    sealer: Arc<dyn Sealer>,
}

impl std::fmt::Debug for RecoveryCodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryCodes").finish_non_exhaustive()
    }
}

impl RecoveryCodes {
    /// The service on `db`, keyed by `sealer`.
    #[must_use]
    pub fn new(db: Db, sealer: Arc<dyn Sealer>) -> Self {
        Self { db, sealer }
    }

    /// Replaces `account`'s codes with a new set and returns it; the codes
    /// are shown once and never stored in plain text.
    ///
    /// # Errors
    ///
    /// [`RecoveryError::NotFound`] for an unknown, disabled or service
    /// account.
    pub async fn regenerate(
        &self,
        account: AccountId,
    ) -> Result<Vec<Zeroizing<String>>, RecoveryError> {
        let mut codes: Vec<Zeroizing<String>> = Vec::with_capacity(CODES_PER_SET);
        while codes.len() < CODES_PER_SET {
            let code = generate_code()?;
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
        let key = self.sealer.derive(MAC_PURPOSE, account.uuid().as_bytes());
        let tags: Vec<Vec<u8>> = codes.iter().map(|c| key.mac(c.as_bytes())).collect();
        let mut tx = self.db.instance_tx().await?;
        let person: Option<AccountId> = sqlx::query_scalar(
            "SELECT id FROM core.accounts \
             WHERE id = $1 AND kind = 'person' AND status = 'active' FOR UPDATE",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        if person.is_none() {
            return Err(RecoveryError::NotFound);
        }
        sqlx::query("DELETE FROM core.recovery_codes WHERE account_id = $1")
            .bind(account)
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "INSERT INTO core.recovery_codes (account_id, code_mac) \
             SELECT $1, tag FROM unnest($2::bytea[]) AS t(tag)",
        )
        .bind(account)
        .bind(&tags)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(codes)
    }

    /// Whether `account` has a code it can still use.
    ///
    /// # Errors
    ///
    /// [`RecoveryError::Db`] when the database fails.
    pub async fn has_unused(&self, account: AccountId) -> Result<bool, RecoveryError> {
        let mut tx = self.db.instance_tx().await?;
        let unused = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.recovery_codes \
                            WHERE account_id = $1 AND used_at IS NULL)",
        )
        .bind(account)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(unused)
    }

    /// Spends `code` if it is one of `account`'s unused codes and the
    /// account is an active person; `false` otherwise. Each code works once, also under concurrent use.
    ///
    /// # Errors
    ///
    /// [`RecoveryError::Db`] when the database fails.
    pub async fn consume(&self, account: AccountId, code: &str) -> Result<bool, RecoveryError> {
        let Some(code) = normalize(code) else {
            return Ok(false);
        };
        let key = self.sealer.derive(MAC_PURPOSE, account.uuid().as_bytes());
        let mut tx = self.db.instance_tx().await?;
        // The account first, as `regenerate` does: a concurrent disable then
        // waits for this attempt, or this attempt sees the disabled status.
        let active: Option<AccountId> = sqlx::query_scalar(
            "SELECT id FROM core.accounts \
             WHERE id = $1 AND kind = 'person' AND status = 'active' FOR SHARE",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        // At most ten rows; locking them serializes concurrent attempts, and
        // a waiting attempt re-reads `used_at` after the first commits.
        let unused: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT code_mac FROM core.recovery_codes \
             WHERE account_id = $1 AND used_at IS NULL FOR UPDATE",
        )
        .bind(account)
        .fetch_all(tx.conn())
        .await?;
        // Read for an inactive or unknown account too, so every attempt runs
        // the same queries.
        if active.is_none() {
            tx.commit().await?;
            return Ok(false);
        }
        let Some(tag) = unused
            .iter()
            .find(|tag| key.verify_mac(code.as_bytes(), tag))
        else {
            tx.commit().await?;
            return Ok(false);
        };
        sqlx::query(
            "UPDATE core.recovery_codes SET used_at = now() \
             WHERE account_id = $1 AND code_mac = $2",
        )
        .bind(account)
        .bind(tag)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(code: &str) -> u64 {
        code.bytes().fold(0, |acc, b| {
            let digit = ALPHABET.iter().position(|&a| a == b).unwrap();
            (acc << 5) | u64::try_from(digit).unwrap()
        })
    }

    #[test]
    fn code_has_60_bits() {
        let codes: Vec<String> = (0..2000)
            .map(|_| generate_code().unwrap().to_string())
            .collect();
        let mut seen_high = false;
        let mut symbols = std::collections::BTreeSet::new();
        for code in &codes {
            assert_eq!(code.len(), CODE_LEN);
            assert_eq!(normalize(code).as_deref(), Some(code));
            let value = decode(code);
            assert!(value < 1 << 60);
            seen_high |= value >> 59 == 1;
            symbols.extend(code.bytes());
        }
        // The top bit and every symbol occur, so all 60 bits are random.
        assert!(seen_high);
        assert_eq!(symbols.len(), 32);
        let mut unique = codes.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), codes.len());
    }

    #[test]
    fn normalize_reads_crockford_lookalikes() {
        assert_eq!(
            normalize("abcd-efgh-jkmn\n").unwrap().as_str(),
            "ABCDEFGHJKMN"
        );
        assert_eq!(
            normalize("o1Il\t2345\u{a0}6789").unwrap().as_str(),
            "011123456789"
        );
        for bad in [
            "",
            "ABCDEFGHJKM",
            "ABCDEFGHJKMNP",
            "ABCDEFGHJKMU",
            "ABCDEFGHJKM!",
        ] {
            assert_eq!(normalize(bad), None, "{bad:?}");
        }
    }
}
