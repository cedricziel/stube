//! A software passkey for tests: a P-256 key that answers WebAuthn
//! registration ("none" attestation) and assertion requests the way a
//! browser and platform authenticator would, with a counter the test sets.
//! Built by hand so a test controls the signature counter, the user
//! verification flag and the user handle.

#![expect(
    clippy::expect_used,
    reason = "a test authenticator fails the test by panicking"
)]

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use webauthn_rs::prelude::{
    CreationChallengeResponse, PublicKeyCredential, RegisterPublicKeyCredential,
    RequestChallengeResponse,
};

/// The origin tests serve from; the RP ID is its host.
pub const ORIGIN: &str = "https://home.example";
const RP_ID: &str = "home.example";

const UP: u8 = 0x01;
const UV: u8 = 0x04;
const AT: u8 = 0x40;

/// One credential on a software authenticator.
#[derive(Debug, Clone)]
pub struct SoftKey {
    key: SigningKey,
    /// The credential ID.
    pub credential_id: Vec<u8>,
    /// The user handle the credential was created for.
    pub user_handle: Vec<u8>,
    /// The counter the next assertion reports, then increments (unless
    /// [`Self::frozen`]).
    pub counter: u32,
    /// Whether the counter stays where it is, like synced passkeys.
    pub frozen: bool,
    /// Whether the authenticator reports user verification.
    pub verified: bool,
}

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn challenge(options: &Value) -> String {
    options["publicKey"]["challenge"]
        .as_str()
        .expect("challenge")
        .to_owned()
}

fn client_data(kind: &str, challenge: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "type": kind,
        "challenge": challenge,
        "origin": ORIGIN,
        "crossOrigin": false,
    }))
    .expect("client data")
}

impl SoftKey {
    /// Creates a credential for `user_handle` in answer to `options`.
    ///
    /// # Panics
    ///
    /// When the options cannot be read.
    #[must_use]
    pub fn register(
        seed: u8,
        options: &CreationChallengeResponse,
    ) -> (Self, RegisterPublicKeyCredential) {
        let options = serde_json::to_value(options).expect("options");
        let user_handle = URL_SAFE_NO_PAD
            .decode(
                options["publicKey"]["user"]["id"]
                    .as_str()
                    .expect("user id"),
            )
            .expect("user id b64");
        let key = SigningKey::from_slice(&[seed.max(1); 32]).expect("key");
        let credential_id = Sha256::digest([seed; 8]).to_vec();
        let point = key.verifying_key().to_sec1_point(false);
        let point = point.as_bytes();
        let mut cose = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20];
        cose.extend_from_slice(&point[1..33]);
        cose.extend_from_slice(&[0x22, 0x58, 0x20]);
        cose.extend_from_slice(&point[33..65]);

        let mut auth_data = Sha256::digest(RP_ID.as_bytes()).to_vec();
        auth_data.push(UP | UV | AT);
        auth_data.extend_from_slice(&0u32.to_be_bytes());
        auth_data.extend_from_slice(&[0; 16]);
        auth_data.extend_from_slice(
            &u16::try_from(credential_id.len())
                .expect("len")
                .to_be_bytes(),
        );
        auth_data.extend_from_slice(&credential_id);
        auth_data.extend_from_slice(&cose);

        let mut attestation = vec![0xa3, 0x63];
        attestation.extend_from_slice(b"fmt");
        attestation.push(0x64);
        attestation.extend_from_slice(b"none");
        attestation.push(0x67);
        attestation.extend_from_slice(b"attStmt");
        attestation.extend_from_slice(&[0xa0, 0x68]);
        attestation.extend_from_slice(b"authData");
        attestation.extend_from_slice(&[0x58, u8::try_from(auth_data.len()).expect("len")]);
        attestation.extend_from_slice(&auth_data);

        let response = serde_json::from_value(json!({
            "id": b64(&credential_id),
            "rawId": b64(&credential_id),
            "type": "public-key",
            "response": {
                "attestationObject": b64(&attestation),
                "clientDataJSON": b64(&client_data("webauthn.create", &challenge(&options))),
            },
            "extensions": {},
        }))
        .expect("registration response");
        let soft = Self {
            key,
            credential_id,
            user_handle,
            counter: 1,
            frozen: false,
            verified: true,
        };
        (soft, response)
    }

    /// Signs an assertion for `options`, as a browser does after the person
    /// picked this discoverable credential.
    ///
    /// # Panics
    ///
    /// When the options cannot be read.
    pub fn assert(&mut self, options: &RequestChallengeResponse) -> PublicKeyCredential {
        let options = serde_json::to_value(options).expect("options");
        let client = client_data("webauthn.get", &challenge(&options));
        let mut auth_data = Sha256::digest(RP_ID.as_bytes()).to_vec();
        auth_data.push(if self.verified { UP | UV } else { UP });
        auth_data.extend_from_slice(&self.counter.to_be_bytes());
        if !self.frozen {
            self.counter += 1;
        }
        let mut signed = auth_data.clone();
        signed.extend_from_slice(&Sha256::digest(&client));
        let signature: Signature = self.key.sign(&signed);
        serde_json::from_value(json!({
            "id": b64(&self.credential_id),
            "rawId": b64(&self.credential_id),
            "type": "public-key",
            "response": {
                "authenticatorData": b64(&auth_data),
                "clientDataJSON": b64(&client),
                "signature": b64(signature.to_der().as_bytes()),
                "userHandle": b64(&self.user_handle),
            },
            "extensions": {},
        }))
        .expect("assertion")
    }
}
