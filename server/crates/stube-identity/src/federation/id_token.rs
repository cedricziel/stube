//! Checks of an upstream ID token (`OpenID` Connect Core §3.1.3.7): the
//! signature against the provider's keys, then issuer, audience, expiry and
//! nonce. Only asymmetric algorithms exist here, so a token cannot name
//! `none` or be "signed" with a public value.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Verifier;
use serde::Deserialize;
use serde_json::Value;
use time::{Duration, OffsetDateTime};

use crate::tokens::jwt::check_signature;
use crate::tokens::keys::KeyAlg;

/// Accepted difference between the provider's clock and ours.
pub(super) const SKEW: Duration = Duration::seconds(60);
/// Longest accepted subject (`OpenID` Connect Core §2).
const MAX_SUBJECT: usize = 255;

/// Why an ID token is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the ID token is not valid: {0}")]
pub(super) struct InvalidIdToken(&'static str);

/// What a valid ID token must match.
#[derive(Debug, Clone, Copy)]
pub(super) struct Expected<'a> {
    /// The provider's issuer.
    pub issuer: &'a str,
    /// Stube's client ID there.
    pub client_id: &'a str,
    /// The nonce of this sign-in.
    pub nonce: &'a str,
    /// The current time.
    pub now: OffsetDateTime,
}

/// The claims Stube reads.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub(super) struct Claims {
    iss: String,
    /// The person at the provider.
    pub sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: i64,
    nonce: Option<String>,
    /// When the provider authenticated the person.
    pub auth_time: Option<i64>,
    /// For display only; it never decides which account signs in.
    pub email: Option<String>,
    /// For display only.
    pub preferred_username: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
}

/// The claims of `token`, once a key in `jwks` (a JWK Set's `keys`) verifies
/// it and it matches `expected`.
///
/// # Errors
///
/// [`InvalidIdToken`] naming the failed check.
pub(super) fn verify(
    token: &str,
    jwks: &[Value],
    expected: &Expected<'_>,
) -> Result<Claims, InvalidIdToken> {
    let malformed = InvalidIdToken("malformed");
    let (input, signature) = token.rsplit_once('.').ok_or(malformed)?;
    let (header, payload) = input.split_once('.').ok_or(malformed)?;
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).map_err(|_| malformed);
    let signature = decode(signature)?;
    let header: Header = serde_json::from_slice(&decode(header)?).map_err(|_| malformed)?;
    let verified = jwks
        .iter()
        .filter(|jwk| usable(jwk, &header))
        .any(|jwk| signed_by(&header.alg, jwk, input.as_bytes(), &signature));
    if !verified {
        return Err(InvalidIdToken("signature"));
    }
    let claims: Claims = serde_json::from_slice(&decode(payload)?).map_err(|_| malformed)?;
    if claims.iss != expected.issuer {
        return Err(InvalidIdToken("iss"));
    }
    let addressed = match &claims.aud {
        Audience::One(aud) => aud == expected.client_id,
        // Several audiences need `azp` to say which one asked.
        Audience::Many(auds) => {
            auds.iter().any(|aud| aud == expected.client_id)
                && (auds.len() == 1 || claims.azp.is_some())
        }
    };
    if !addressed
        || claims
            .azp
            .as_deref()
            .is_some_and(|azp| azp != expected.client_id)
    {
        return Err(InvalidIdToken("aud"));
    }
    if claims.exp <= (expected.now - SKEW).unix_timestamp() {
        return Err(InvalidIdToken("exp"));
    }
    if claims.nonce.as_deref() != Some(expected.nonce) {
        return Err(InvalidIdToken("nonce"));
    }
    if claims.sub.is_empty() || claims.sub.len() > MAX_SUBJECT {
        return Err(InvalidIdToken("sub"));
    }
    Ok(claims)
}

/// Whether `jwk` may have signed a token with `header`: a signing key that
/// contradicts neither its `kid` nor its `alg`.
fn usable(jwk: &Value, header: &Header) -> bool {
    let agrees = |member: &str, value: &str| jwk[member].as_str().is_none_or(|v| v == value);
    agrees("use", "sig")
        && agrees("alg", &header.alg)
        && header.kid.as_deref().is_none_or(|kid| agrees("kid", kid))
}

fn signed_by(alg: &str, jwk: &Value, input: &[u8], signature: &[u8]) -> bool {
    match alg {
        "ES256" => es256(jwk, input, signature).is_some(),
        _ => KeyAlg::from_jose(alg)
            .is_some_and(|alg| check_signature(alg, jwk, input, signature).is_ok()),
    }
}

/// `ES256` (RFC 7518 §3.4): `r || s` over P-256 with SHA-256.
fn es256(jwk: &Value, input: &[u8], signature: &[u8]) -> Option<()> {
    if jwk["kty"] != "EC" || jwk["crv"] != "P-256" {
        return None;
    }
    let coordinate = |name: &str| -> Option<[u8; 32]> {
        URL_SAFE_NO_PAD
            .decode(jwk[name].as_str()?)
            .ok()?
            .try_into()
            .ok()
    };
    // SEC 1 uncompressed point; the key parser checks it is on the curve.
    let mut point = vec![0x04];
    point.extend_from_slice(&coordinate("x")?);
    point.extend_from_slice(&coordinate("y")?);
    let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(&point).ok()?;
    let signature = p256::ecdsa::Signature::from_slice(signature).ok()?;
    key.verify(input, &signature).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use serde_json::json;

    const NOW: i64 = 1_800_000_000;

    fn b64(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    fn key(seed: u8, kid: &str) -> (p256::ecdsa::SigningKey, Value) {
        let key = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
        let point = key.verifying_key().to_sec1_point(false);
        let point = point.as_bytes();
        let jwk = json!({
            "kty": "EC", "crv": "P-256", "alg": "ES256", "use": "sig", "kid": kid,
            "x": b64(&point[1..33]), "y": b64(&point[33..65]),
        });
        (key, jwk)
    }

    fn sign(key: &p256::ecdsa::SigningKey, header: &Value, claims: &Value) -> String {
        let input = format!(
            "{}.{}",
            b64(header.to_string().as_bytes()),
            b64(claims.to_string().as_bytes())
        );
        let signature: p256::ecdsa::Signature = key.sign(input.as_bytes());
        format!("{input}.{}", b64(&signature.to_bytes()))
    }

    fn claims(overrides: &Value) -> Value {
        let mut claims = json!({
            "iss": "https://idm.example", "sub": "alice", "aud": "stube", "nonce": "n",
            "exp": NOW + 600, "auth_time": NOW,
        });
        for (name, value) in overrides.as_object().unwrap() {
            claims[name] = value.clone();
        }
        claims
    }

    fn check(token: &str, jwks: &[Value]) -> Result<Claims, InvalidIdToken> {
        verify(
            token,
            jwks,
            &Expected {
                issuer: "https://idm.example",
                client_id: "stube",
                nonce: "n",
                now: OffsetDateTime::from_unix_timestamp(NOW).unwrap(),
            },
        )
    }

    #[test]
    fn es256_token_verifies_with_the_named_key_only() {
        let (signer, jwk) = key(7, "a");
        let (_, other) = key(8, "b");
        let header = json!({ "alg": "ES256", "kid": "a" });
        let token = sign(&signer, &header, &claims(&json!({})));
        assert_eq!(
            check(&token, &[other.clone(), jwk.clone()]).unwrap().sub,
            "alice"
        );
        assert_eq!(check(&token, &[other]).unwrap_err().0, "signature");

        let encryption = json!({ "use": "enc" });
        let mut wrong_use = jwk.clone();
        wrong_use["use"] = encryption["use"].clone();
        assert_eq!(check(&token, &[wrong_use]).unwrap_err().0, "signature");

        let (head, _) = token.rsplit_once('.').unwrap();
        assert!(
            check(
                &format!("{head}.{}", b64(&[1; 64])),
                std::slice::from_ref(&jwk)
            )
            .is_err()
        );
        // A symmetric or absent algorithm never verifies.
        for alg in ["none", "HS256"] {
            let token = sign(
                &signer,
                &json!({ "alg": alg, "kid": "a" }),
                &claims(&json!({})),
            );
            assert_eq!(
                check(&token, std::slice::from_ref(&jwk)).unwrap_err().0,
                "signature"
            );
        }
    }

    #[test]
    fn mismatched_claims_are_refused() {
        let (signer, jwk) = key(7, "a");
        let header = json!({ "alg": "ES256", "kid": "a" });
        for (overrides, failed) in [
            (json!({ "iss": "https://evil.example" }), "iss"),
            (json!({ "aud": "other" }), "aud"),
            (json!({ "aud": ["stube", "other"] }), "aud"),
            (json!({ "aud": ["stube", "other"], "azp": "other" }), "aud"),
            (json!({ "azp": "other" }), "aud"),
            (json!({ "exp": NOW - 60 }), "exp"),
            (json!({ "nonce": "other" }), "nonce"),
            (json!({ "nonce": null }), "nonce"),
            (json!({ "sub": "" }), "sub"),
        ] {
            let token = sign(&signer, &header, &claims(&overrides));
            assert_eq!(
                check(&token, std::slice::from_ref(&jwk)).unwrap_err().0,
                failed,
                "{overrides}"
            );
        }
        let several = claims(&json!({ "aud": ["stube", "other"], "azp": "stube" }));
        assert!(check(&sign(&signer, &header, &several), &[jwk]).is_ok());
    }
}
