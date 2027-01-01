//! Token signing keys (design.md §9): one `EdDSA` key signs access tokens, one
//! `RS256` key signs ID tokens by default (`OpenID` Connect Discovery requires
//! `RS256`). Private keys are sealed with the instance `Sealer`; public keys
//! are published as a JWK Set.
//!
//! Rotation runs hourly per algorithm, under one transaction-scoped
//! advisory lock so concurrent checks cannot create two keys:
//! - an empty table gets an active key at once;
//! - 29 days after the current key activated, a pending key is published
//!   and activates 24 hours later, so verifiers learn it before first use;
//! - once a newer key is active, older ones retire and leave the JWK Set 24
//!   hours later (outstanding tokens live at most 10 minutes), after which
//!   their rows are deleted.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::pkcs8::EncodePrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::traits::PublicKeyParts;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::sealer::{SealError, Sealer};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::clock::Clock;
use crate::crypto::fill_random;

/// `Sealer` purpose of a private key; the context is the key's `kid`.
pub const SEAL_PURPOSE: &str = "identity/signing-key/v1";
/// A key is replaced this long after it activated.
pub const ROTATE_AFTER: Duration = Duration::days(29);
/// A new key is published this long before it signs anything.
pub const PUBLISH_AHEAD: Duration = Duration::hours(24);
/// A retired key stays in the JWK Set this long.
pub const KEEP_PUBLISHED: Duration = Duration::hours(24);
const RSA_BITS: usize = 2048;

/// A signing algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyAlg {
    /// Ed25519; access tokens and opt-in ID tokens.
    EdDSA,
    /// RSA PKCS#1 v1.5 with SHA-256; ID tokens by default.
    RS256,
}

impl KeyAlg {
    /// Every algorithm the provider keeps a key for.
    pub const ALL: [Self; 2] = [Self::EdDSA, Self::RS256];

    /// The JOSE `alg` value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EdDSA => "EdDSA",
            Self::RS256 => "RS256",
        }
    }

    /// The algorithm a JOSE `alg` value names, if the provider keeps keys
    /// for it.
    #[must_use]
    pub fn from_jose(alg: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == alg)
    }
}

/// A key operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum KeyError {
    /// No active key exists for the algorithm.
    #[error("no active {0} signing key")]
    NoActiveKey(&'static str),
    /// Generating or encoding a key failed.
    #[error("signing key could not be processed: {0}")]
    Crypto(String),
    /// Sealing or opening a private key failed.
    #[error(transparent)]
    Seal(#[from] SealError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for KeyError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The key that signs now, unsealed.
#[derive(Clone)]
pub struct ActiveKey {
    /// Its `kid`.
    pub kid: String,
    /// Its algorithm.
    pub alg: KeyAlg,
    /// PKCS#1 DER (`RS256`) or PKCS#8 DER (`EdDSA`), as `jsonwebtoken` reads it.
    pub private_der: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for ActiveKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActiveKey")
            .field("kid", &self.kid)
            .field("alg", &self.alg)
            .finish_non_exhaustive()
    }
}

/// A freshly generated key.
pub(crate) struct NewKey {
    pub(crate) kid: String,
    pub(crate) private_der: Zeroizing<Vec<u8>>,
    pub(crate) public_jwk: Value,
}

pub(super) fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The RFC 7638 JWK thumbprint over `required` (the key type's required
/// members, already in lexicographic order).
fn thumbprint(required: &[(&str, &str)]) -> String {
    let members: Vec<String> = required
        .iter()
        .map(|(name, value)| format!("\"{name}\":\"{value}\""))
        .collect();
    b64(&Sha256::digest(
        format!("{{{}}}", members.join(",")).as_bytes(),
    ))
}

pub(crate) fn generate(alg: KeyAlg) -> Result<NewKey, KeyError> {
    match alg {
        KeyAlg::EdDSA => {
            let mut seed = Zeroizing::new([0u8; 32]);
            fill_random(seed.as_mut_slice()).map_err(|e| KeyError::Crypto(e.to_string()))?;
            let key = ed25519_dalek::SigningKey::from_bytes(&seed);
            let x = b64(key.verifying_key().as_bytes());
            let kid = thumbprint(&[("crv", "Ed25519"), ("kty", "OKP"), ("x", &x)]);
            let der = key
                .to_pkcs8_der()
                .map_err(|e| KeyError::Crypto(e.to_string()))?;
            Ok(NewKey {
                public_jwk: json!({
                    "kty": "OKP", "crv": "Ed25519", "x": x,
                    "kid": kid, "alg": "EdDSA", "use": "sig",
                }),
                kid,
                private_der: Zeroizing::new(der.as_bytes().to_vec()),
            })
        }
        KeyAlg::RS256 => {
            let key = rsa::PrivateKey::new(&mut getrandom::SysRng, RSA_BITS)
                .map_err(|e| KeyError::Crypto(e.to_string()))?;
            let strip = |bytes: Box<[u8]>| {
                let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
                bytes[start..].to_vec()
            };
            let n = b64(&strip(key.n().to_be_bytes()));
            let e = b64(&strip(key.e().to_be_bytes()));
            let kid = thumbprint(&[("e", &e), ("kty", "RSA"), ("n", &n)]);
            let der = key
                .to_pkcs1_der()
                .map_err(|e| KeyError::Crypto(e.to_string()))?;
            Ok(NewKey {
                public_jwk: json!({
                    "kty": "RSA", "n": n, "e": e,
                    "kid": kid, "alg": "RS256", "use": "sig",
                }),
                kid,
                private_der: Zeroizing::new(der.as_bytes().to_vec()),
            })
        }
    }
}

/// The signing keys in `core.signing_keys`.
#[derive(Clone)]
pub struct SigningKeys {
    db: Db,
    sealer: Arc<dyn Sealer>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for SigningKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SigningKeys").finish_non_exhaustive()
    }
}

impl SigningKeys {
    /// The keys stored in `db`, sealed with `sealer`.
    #[must_use]
    pub fn new(db: Db, sealer: Arc<dyn Sealer>, clock: Arc<dyn Clock>) -> Self {
        Self { db, sealer, clock }
    }

    /// One rotation check for every algorithm (run at start and hourly).
    ///
    /// # Errors
    ///
    /// [`KeyError`] when generating, sealing or storing fails.
    pub async fn rotate(&self) -> Result<(), KeyError> {
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('stube/identity/signing-keys', 0))",
        )
        .execute(tx.conn())
        .await?;
        for alg in KeyAlg::ALL {
            self.rotate_alg(&mut tx, alg, now).await?;
        }
        sqlx::query("DELETE FROM core.signing_keys WHERE unpublish_at <= $1")
            .bind(now)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn rotate_alg(
        &self,
        tx: &mut InstanceTx,
        alg: KeyAlg,
        now: OffsetDateTime,
    ) -> Result<(), KeyError> {
        let newest_active: Option<OffsetDateTime> = sqlx::query_scalar(
            "SELECT max(activate_at) FROM core.signing_keys WHERE alg = $1 AND activate_at <= $2",
        )
        .bind(alg.as_str())
        .bind(now)
        .fetch_one(tx.conn())
        .await?;
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.signing_keys WHERE alg = $1 AND activate_at > $2)",
        )
        .bind(alg.as_str())
        .bind(now)
        .fetch_one(tx.conn())
        .await?;
        match newest_active {
            None if !pending => self.insert(tx, alg, now, now).await?,
            Some(active) if !pending && now >= active + ROTATE_AFTER => {
                self.insert(tx, alg, now, now + PUBLISH_AHEAD).await?;
            }
            _ => {}
        }
        if let Some(active) = newest_active {
            // Older keys retired when the newer one began to sign, whenever
            // this check notices.
            sqlx::query(
                "UPDATE core.signing_keys SET retire_at = $2, unpublish_at = $3 \
                 WHERE alg = $1 AND activate_at < $2 AND retire_at IS NULL",
            )
            .bind(alg.as_str())
            .bind(active)
            .bind(active + KEEP_PUBLISHED)
            .execute(tx.conn())
            .await?;
        }
        Ok(())
    }

    async fn insert(
        &self,
        tx: &mut InstanceTx,
        alg: KeyAlg,
        publish_at: OffsetDateTime,
        activate_at: OffsetDateTime,
    ) -> Result<(), KeyError> {
        let key = tokio::task::spawn_blocking(move || generate(alg))
            .await
            .map_err(|e| KeyError::Crypto(e.to_string()))??;
        let sealed = self
            .sealer
            .seal(SEAL_PURPOSE, key.kid.as_bytes(), &key.private_der)?;
        sqlx::query(
            "INSERT INTO core.signing_keys \
               (kid, alg, private_key_sealed, public_jwk, publish_at, activate_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&key.kid)
        .bind(alg.as_str())
        .bind(sealed)
        .bind(&key.public_jwk)
        .bind(publish_at)
        .bind(activate_at)
        .execute(tx.conn())
        .await?;
        tracing::info!(kid = %key.kid, alg = alg.as_str(), %activate_at, "created a signing key");
        Ok(())
    }

    /// The JWK Set: every published key, newest first.
    ///
    /// # Errors
    ///
    /// [`KeyError::Db`].
    pub async fn jwks(&self) -> Result<Value, KeyError> {
        let mut tx = self.db.instance_tx().await?;
        let keys = self.published(&mut tx).await?;
        tx.commit().await?;
        Ok(json!({ "keys": keys }))
    }

    /// The published public keys, newest first, read in `tx`.
    ///
    /// # Errors
    ///
    /// [`KeyError::Db`].
    pub(crate) async fn published(&self, tx: &mut InstanceTx) -> Result<Vec<Value>, KeyError> {
        Ok(sqlx::query_scalar(
            "SELECT public_jwk FROM core.signing_keys \
             WHERE publish_at <= $1 AND (unpublish_at IS NULL OR unpublish_at > $1) \
             ORDER BY activate_at DESC, kid",
        )
        .bind(self.clock.now())
        .fetch_all(tx.conn())
        .await?)
    }

    /// The key that signs with `alg` now: the newest active one, unsealed.
    ///
    /// # Errors
    ///
    /// [`KeyError::NoActiveKey`] before the first rotation check, or
    /// [`KeyError::Seal`] when the key does not open.
    pub async fn active(&self, alg: KeyAlg) -> Result<ActiveKey, KeyError> {
        let mut tx = self.db.instance_tx().await?;
        let key = self.active_in(&mut tx, alg).await?;
        tx.commit().await?;
        Ok(key)
    }

    /// [`Self::active`], read in `tx`: a caller that holds a transaction must not
    /// wait for a second connection.
    pub(crate) async fn active_in(
        &self,
        tx: &mut InstanceTx,
        alg: KeyAlg,
    ) -> Result<ActiveKey, KeyError> {
        let now = self.clock.now();
        let row: Option<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT kid, private_key_sealed FROM core.signing_keys \
             WHERE alg = $1 AND activate_at <= $2 ORDER BY activate_at DESC LIMIT 1",
        )
        .bind(alg.as_str())
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        let (kid, sealed) = row.ok_or(KeyError::NoActiveKey(alg.as_str()))?;
        let private_der =
            Zeroizing::new(self.sealer.open(SEAL_PURPOSE, kid.as_bytes(), &sealed)?);
        Ok(ActiveKey {
            kid,
            alg,
            private_der,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbprint_matches_rfc_7638_example() {
        // RFC 7638 §3.1.
        let n = "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw";
        assert_eq!(
            thumbprint(&[("e", "AQAB"), ("kty", "RSA"), ("n", n)]),
            "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs"
        );
    }
}
