//! JSON Web Tokens (design.md §4): RFC 9068 access tokens signed with the
//! active `EdDSA` key and `OpenID` Connect ID tokens signed with `RS256` (or
//! `EdDSA` when the client chose it), as JWS compact serialisations.
//!
//! Only the two algorithms the provider keeps keys for exist here, so no
//! token can name `none` or an HMAC algorithm and be accepted.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::pkcs8::DecodePrivateKey;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::signature::{SignatureEncoding, Signer, Verifier};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stube_sdk::{AccountId, HouseholdId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::keys::{ActiveKey, KeyAlg, KeyError, b64};

/// How long access and ID tokens are valid.
pub const TOKEN_LIFETIME: Duration = Duration::seconds(600);
/// The `typ` of an access token (RFC 9068 §2.1).
pub const ACCESS_TYP: &str = "at+jwt";
/// The `typ` of an ID token.
pub const ID_TYP: &str = "JWT";

/// What an access token stands for (the `kind` claim).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum TokenKind {
    /// A person through an app.
    User,
    /// A person through an MCP client (audience `<public_url>/mcp`).
    Agent,
    /// A household service account.
    Service,
    /// A share link; only `LinkTokenIssuer` mints these.
    Link,
}

/// The `amr` value of a sign-in that a person approved from another device. Stube's
/// own: RFC 8176 registers none for it.
pub const AMR_DEVICE: &str = "device";

/// The claims of an access token; no other private claim is ever issued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AccessClaims {
    /// The issuer.
    pub iss: String,
    /// The account's global ID.
    pub sub: String,
    /// The resource.
    pub aud: String,
    /// Expiry, in seconds since the epoch.
    pub exp: i64,
    /// Issue time, in seconds since the epoch.
    pub iat: i64,
    /// A `UUIDv7` naming this token.
    pub jti: Uuid,
    /// The client.
    pub client_id: String,
    /// The granted scopes, space-separated.
    pub scope: String,
    /// The bound household's global ID; absent only on `instance:admin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hh: Option<String>,
    /// What the token stands for.
    pub kind: TokenKind,
    /// The refresh family (the session of the grant).
    pub sid: Uuid,
    /// When the account authenticated, for interactive grants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_time: Option<i64>,
    /// [`AMR_DEVICE`] for a device's sign-in, else empty: nobody authenticated on
    /// the device, so its token never counts as a recent sign-in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amr: Vec<String>,
}

impl AccessClaims {
    /// When the refresh or code behind the token was answered. Not `iat`: an
    /// exchanged token has a later one but its subject's `exp`, and one from a
    /// refresh retry is dated after every earlier token of its family, by `exp`.
    #[must_use]
    pub fn answered_at(&self) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(self.exp - TOKEN_LIFETIME.whole_seconds())
            .unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }
}

/// What an access token is issued for.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AccessGrant<'a> {
    /// The issuer.
    pub issuer: &'a str,
    /// The account.
    pub account: AccountId,
    /// The bound household; `None` only for `instance:admin`.
    pub household: Option<HouseholdId>,
    /// The resource (audience).
    pub resource: &'a str,
    /// The client.
    pub client_id: &'a str,
    /// The granted scopes.
    pub scopes: &'a [String],
    /// What the token stands for.
    pub kind: TokenKind,
    /// The refresh family.
    pub sid: Uuid,
    /// When the account authenticated, for interactive grants.
    pub auth_time: Option<OffsetDateTime>,
    /// Whether a person approved the sign-in from another device.
    pub device: bool,
}

impl AccessGrant<'_> {
    /// The claims of a token for this grant issued at `now`.
    #[must_use]
    pub fn claims(&self, now: OffsetDateTime) -> AccessClaims {
        AccessClaims {
            iss: self.issuer.to_owned(),
            sub: self.account.to_string(),
            aud: self.resource.to_owned(),
            exp: (now + TOKEN_LIFETIME).unix_timestamp(),
            iat: now.unix_timestamp(),
            jti: Uuid::now_v7(),
            client_id: self.client_id.to_owned(),
            scope: self.scopes.join(" "),
            hh: self.household.map(|h| h.to_string()),
            kind: self.kind,
            sid: self.sid,
            auth_time: self.auth_time.map(OffsetDateTime::unix_timestamp),
            amr: self
                .device
                .then(|| AMR_DEVICE.to_owned())
                .into_iter()
                .collect(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Header {
    alg: String,
    typ: String,
    kid: String,
}

/// Signs `claims` with `key` as a JWS compact serialisation with header
/// `typ`.
///
/// # Errors
///
/// [`KeyError::Crypto`] when the key does not decode or `claims` does not
/// serialise.
pub fn sign<T: Serialize>(key: &ActiveKey, typ: &str, claims: &T) -> Result<String, KeyError> {
    let crypto = |e: &dyn std::fmt::Display| KeyError::Crypto(e.to_string());
    let header = Header {
        alg: key.alg.as_str().to_owned(),
        typ: typ.to_owned(),
        kid: key.kid.clone(),
    };
    let header = serde_json::to_vec(&header).map_err(|e| crypto(&e))?;
    let payload = serde_json::to_vec(claims).map_err(|e| crypto(&e))?;
    let input = format!("{}.{}", b64(&header), b64(&payload));
    let signature = match key.alg {
        KeyAlg::EdDSA => ed25519_dalek::SigningKey::from_pkcs8_der(&key.private_der)
            .map_err(|e| crypto(&e))?
            .sign(input.as_bytes())
            .to_bytes()
            .to_vec(),
        KeyAlg::RS256 => {
            let private =
                rsa::PrivateKey::from_pkcs1_der(&key.private_der).map_err(|e| crypto(&e))?;
            rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new(private)
                .try_sign(input.as_bytes())
                .map_err(|e| crypto(&e))?
                .to_vec()
        }
    };
    Ok(format!("{input}.{}", b64(&signature)))
}

/// A token that failed verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid token")]
pub struct InvalidToken;

/// A verified token: its header `typ` and its claims.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Verified {
    /// The header `typ`.
    pub typ: String,
    /// The header `alg`.
    pub alg: KeyAlg,
    /// The claims.
    pub claims: Value,
}

/// Checks the signature of `token` against the published key its `kid`
/// names in `jwks` (a JWK Set's `keys`); the key's `alg` must match the
/// header's. Claims are not checked.
///
/// # Errors
///
/// [`InvalidToken`].
pub fn verify_signature(token: &str, jwks: &[Value]) -> Result<Verified, InvalidToken> {
    let mut parts = token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(signature_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(InvalidToken);
    };
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).map_err(|_| InvalidToken);
    let header: Header = serde_json::from_slice(&decode(header_b64)?).map_err(|_| InvalidToken)?;
    let alg = KeyAlg::from_jose(&header.alg).ok_or(InvalidToken)?;
    let jwk = jwks
        .iter()
        .find(|k| k["kid"] == header.kid.as_str() && k["alg"] == header.alg.as_str())
        .ok_or(InvalidToken)?;
    let signature = decode(signature_b64)?;
    let input = &token.as_bytes()[..header_b64.len() + 1 + payload_b64.len()];
    check_signature(alg, jwk, input, &signature)?;
    let claims = serde_json::from_slice(&decode(payload_b64)?).map_err(|_| InvalidToken)?;
    Ok(Verified {
        typ: header.typ,
        alg,
        claims,
    })
}

/// Checks `signature` over `input` with the public key `jwk`.
///
/// # Errors
///
/// [`InvalidToken`], also for a key that is not one of `alg`.
pub(crate) fn check_signature(
    alg: KeyAlg,
    jwk: &Value,
    input: &[u8],
    signature: &[u8],
) -> Result<(), InvalidToken> {
    let member = |name: &str| {
        URL_SAFE_NO_PAD
            .decode(jwk[name].as_str().ok_or(InvalidToken)?)
            .map_err(|_| InvalidToken)
    };
    match alg {
        KeyAlg::EdDSA => {
            let x: [u8; 32] = member("x")?.try_into().map_err(|_| InvalidToken)?;
            let signature =
                ed25519_dalek::Signature::from_slice(signature).map_err(|_| InvalidToken)?;
            ed25519_dalek::VerifyingKey::from_bytes(&x)
                .and_then(|key| key.verify_strict(input, &signature))
                .map_err(|_| InvalidToken)?;
        }
        KeyAlg::RS256 => {
            let n = rsa::BoxedUint::from_be_slice_vartime(&member("n")?);
            let e = rsa::BoxedUint::from_be_slice_vartime(&member("e")?);
            let key = rsa::PublicKey::new(n, e).map_err(|_| InvalidToken)?;
            let signature =
                rsa::pkcs1v15::Signature::try_from(signature).map_err(|_| InvalidToken)?;
            rsa::pkcs1v15::VerifyingKey::<sha2::Sha256>::new(key)
                .verify(input, &signature)
                .map_err(|_| InvalidToken)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::keys::generate;

    fn active(alg: KeyAlg) -> (ActiveKey, Value) {
        let key = generate(alg).unwrap_or_else(|_| unreachable!());
        (
            ActiveKey {
                kid: key.kid,
                alg,
                private_der: key.private_der,
            },
            key.public_jwk,
        )
    }

    #[test]
    fn access_token_claims_match_spec() {
        let (key, jwk) = active(KeyAlg::EdDSA);
        let account = AccountId::new();
        let household = HouseholdId::new();
        let sid = Uuid::now_v7();
        let now =
            OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap_or_else(|_| unreachable!());
        let scopes = vec!["openid".to_owned(), "files:read".to_owned()];
        let grant = AccessGrant {
            issuer: "https://home.example",
            account,
            household: Some(household),
            resource: "https://home.example/api",
            client_id: "stube-app",
            scopes: &scopes,
            kind: TokenKind::User,
            sid,
            auth_time: Some(now - Duration::minutes(3)),
            device: false,
        };
        let token = sign(&key, ACCESS_TYP, &grant.claims(now)).unwrap_or_else(|_| unreachable!());
        let verified = verify_signature(&token, &[jwk]).unwrap_or_else(|_| unreachable!());
        assert_eq!(verified.typ, "at+jwt");
        assert_eq!(verified.alg, KeyAlg::EdDSA);
        let claims = verified
            .claims
            .as_object()
            .unwrap_or_else(|| unreachable!());
        let mut names: Vec<&str> = claims.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "aud",
                "auth_time",
                "client_id",
                "exp",
                "hh",
                "iat",
                "iss",
                "jti",
                "kind",
                "scope",
                "sid",
                "sub"
            ]
        );
        assert_eq!(claims["sub"], account.to_string());
        assert!(
            claims["sub"]
                .as_str()
                .is_some_and(|s| s.starts_with("stube:core:account:"))
        );
        assert_eq!(
            claims["hh"],
            format!("stube:core:household:{}", household.uuid())
        );
        assert_eq!(claims["kind"], "user");
        assert_eq!(claims["sid"], sid.to_string());
        assert_eq!(claims["scope"], "openid files:read");
        assert_eq!(
            claims["exp"].as_i64().unwrap_or_default() - claims["iat"].as_i64().unwrap_or_default(),
            600
        );
        let jti: Uuid =
            serde_json::from_value(claims["jti"].clone()).unwrap_or_else(|_| unreachable!());
        assert_eq!(jti.get_version_num(), 7);

        // instance:admin tokens carry no `hh`.
        let admin = AccessGrant {
            household: None,
            ..grant
        };
        assert!(
            serde_json::to_value(admin.claims(now))
                .unwrap_or_default()
                .get("hh")
                .is_none()
        );
    }

    #[test]
    fn rs256_round_trip_and_tampering() {
        let (key, jwk) = active(KeyAlg::RS256);
        let token =
            sign(&key, ID_TYP, &serde_json::json!({"sub": "x"})).unwrap_or_else(|_| unreachable!());
        let verified =
            verify_signature(&token, std::slice::from_ref(&jwk)).unwrap_or_else(|_| unreachable!());
        assert_eq!(verified.alg, KeyAlg::RS256);
        let (head, _) = token.rsplit_once('.').unwrap_or_else(|| unreachable!());
        let forged = format!("{head}.{}", b64(&[0; 256]));
        assert!(verify_signature(&forged, &[jwk]).is_err());
    }
}
