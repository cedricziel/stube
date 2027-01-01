//! One release on GitHub and its two files.

use std::fmt::Write as _;

use bytes::Bytes;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest as _, Sha256};
use stube_sdk::EgressError;
use stube_sdk::http_outbound::{HttpOutbound, OutboundRequest, OutboundResponse};
use stube_wasm::{Limits, MANIFEST};

use super::Failure;

/// Everything that fetching a release contacts: the API, the address of a file, and the
/// storage that this address leads to.
pub const HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "release-assets.githubusercontent.com",
];

/// The files of a release that its author cannot change any more.
#[derive(Debug)]
pub(super) struct Release {
    pub(super) repository_id: i64,
    pub(super) manifest: Bytes,
    pub(super) component: Bytes,
}

#[derive(Deserialize)]
struct Repository {
    id: i64,
}

#[derive(Deserialize)]
struct Described {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    immutable: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

/// Fetches the release of `version` in `repository`, which is `owner/name`.
pub(super) async fn release(
    outbound: &dyn HttpOutbound,
    repository: &str,
    version: &str,
) -> Result<Release, Failure> {
    let about = format!("https://api.github.com/repos/{repository}");
    let Repository { id } = describe(outbound, &about)
        .await?
        .ok_or(Failure::NoRepository)?;
    // By its ID, so that the files come from the repository that is pinned.
    let tagged =
        |tag: String| format!("https://api.github.com/repositories/{id}/releases/tags/{tag}");
    let mut described: Option<Described> =
        describe(outbound, &tagged(format!("v{version}"))).await?;
    if described.is_none() {
        described = describe(outbound, &tagged(version.to_owned())).await?;
    }
    let described = described.ok_or(Failure::NoRelease)?;
    if described.draft || !described.immutable {
        return Err(Failure::Changeable);
    }
    Ok(Release {
        repository_id: id,
        manifest: file(outbound, &described, "module.toml", MANIFEST).await?,
        component: file(
            outbound,
            &described,
            "module.wasm",
            Limits::default().component,
        )
        .await?,
    })
}

/// What the API says at `url`; `None` if nothing is there.
async fn describe<T: DeserializeOwned>(
    outbound: &dyn HttpOutbound,
    url: &str,
) -> Result<Option<T>, Failure> {
    let request = OutboundRequest::get(url, "application/vnd.github+json");
    let answer = outbound
        .send(request)
        .await
        .map_err(|_| Failure::Unreachable)?;
    if answer.status == 404 {
        return Ok(None);
    }
    let body = success(answer)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|_| Failure::Unreachable)
}

fn success(answer: OutboundResponse) -> Result<Bytes, Failure> {
    match answer.status {
        200 => Ok(answer.body),
        403 | 429 => Err(Failure::Busy),
        _ => Err(Failure::Unreachable),
    }
}

async fn file(
    outbound: &dyn HttpOutbound,
    release: &Described,
    name: &str,
    limit: usize,
) -> Result<Bytes, Failure> {
    let mut assets = release.assets.iter();
    let asset = assets
        .find(|asset| asset.name == name)
        .ok_or(Failure::NoFile)?;
    let limit = limit as u64;
    if asset.size > limit {
        return Err(Failure::TooLarge);
    }
    let mut request = OutboundRequest::get(&asset.browser_download_url, "application/octet-stream");
    request.max_response_bytes = Some(limit);
    let answer = outbound.send(request).await.map_err(|error| match error {
        EgressError::ResponseTooLarge => Failure::TooLarge,
        _ => Failure::Unreachable,
    })?;
    let body = success(answer)?;
    let hashed = body.clone();
    let digest = tokio::task::spawn_blocking(move || {
        let mut digest = String::from("sha256:");
        for byte in Sha256::digest(&hashed) {
            let _ = write!(digest, "{byte:02x}");
        }
        digest
    })
    .await
    .map_err(Failure::unfit)?;
    if body.len() as u64 != asset.size || asset.digest.as_ref() != Some(&digest) {
        return Err(Failure::Digest);
    }
    Ok(body)
}
