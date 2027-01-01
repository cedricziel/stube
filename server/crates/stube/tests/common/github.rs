//! A made-up GitHub with the releases of `ada/shelf`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Mutex;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use stube::module_packages::HOSTS;
use stube_sdk::http_outbound::{HttpOutbound, OutboundRequest, OutboundResponse};
use stube_sdk::{BoxFuture, EgressError};

pub(crate) const COMPONENT: &[u8] =
    include_bytes!("../../../stube-wasm/tests/components/contract-1.63.wasm");
pub(crate) const API: &str = "https://api.github.com/repos/ada/shelf";
const BY_ID: &str = "https://api.github.com/repositories/7";
pub(crate) const FILES: &str = "https://github.com/ada/shelf/releases/download";

/// Answers by address, and everything else as GitHub does for what it does not know.
#[derive(Default)]
pub(crate) struct GitHub {
    /// Gets every question and never answers.
    pub(crate) silent: bool,
    pub(crate) answers: Mutex<BTreeMap<String, (u16, Vec<u8>)>>,
    pub(crate) asked: Mutex<Vec<String>>,
}

impl HttpOutbound for GitHub {
    fn check(&self, _: &str) -> Result<(), EgressError> {
        Ok(())
    }

    fn send(
        &self,
        request: OutboundRequest,
    ) -> BoxFuture<'_, Result<OutboundResponse, EgressError>> {
        let host = url::Url::parse(&request.url).unwrap();
        assert!(HOSTS.contains(&host.host_str().unwrap()));
        self.asked.lock().unwrap().push(request.url.clone());
        let answer = self.answers.lock().unwrap().get(&request.url).cloned();
        let silent = self.silent;
        Box::pin(async move {
            if silent {
                std::future::pending::<()>().await;
            }
            let (status, body) = answer.unwrap_or((404, b"{}".to_vec()));
            if request
                .max_response_bytes
                .is_some_and(|limit| body.len() as u64 > limit)
            {
                return Err(EgressError::ResponseTooLarge);
            }
            Ok(OutboundResponse::new(status, body, "github.com"))
        })
    }
}

/// `bytes` in hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap();
        hex
    })
}

/// A `module.toml`.
pub(crate) fn manifest(id: &str, version: &str) -> String {
    format!("id = \"{id}\"\nname = \"Shelf\"\nversion = \"{version}\"\ncontract = \"^1.63\"\n")
}

impl GitHub {
    /// The addresses that were asked for.
    pub(crate) fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// Answers at `url` with `status` and `body`.
    pub(crate) fn says(&self, url: &str, status: u16, body: impl Into<Vec<u8>>) {
        let answer = (status, body.into());
        self.answers.lock().unwrap().insert(url.to_owned(), answer);
    }

    /// Publishes version 1.0.0 under `tag`.
    pub(crate) fn publishes(&self, tag: &str, manifest: &str, component: &[u8]) -> Value {
        self.says(API, 200, json!({"id": 7}).to_string());
        let files = [
            ("module.toml", manifest.as_bytes()),
            ("module.wasm", component),
        ];
        let assets = files.map(|(name, bytes)| {
            let url = format!("{FILES}/{tag}/{name}");
            self.says(&url, 200, bytes);
            json!({
                "name": name,
                "size": bytes.len(),
                "digest": format!("sha256:{}", hex(&Sha256::digest(bytes))),
                "browser_download_url": url,
            })
        });
        let release = json!({"draft": false, "immutable": true, "assets": assets});
        self.release(tag, &release);
        release
    }

    /// Describes the release under `tag`.
    pub(crate) fn release(&self, tag: &str, release: &Value) {
        let url = format!("{BY_ID}/releases/tags/{tag}");
        self.says(&url, 200, release.to_string());
    }
}
