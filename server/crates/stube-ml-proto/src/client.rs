//! The photos module's client for the ML worker (photo-intelligence design D1 and D3):
//! it talks to the configured URL only, follows no redirects and maps the worker's RFC
//! 9457 problems to [`MlError`].

use std::time::Duration;

use reqwest::header::RETRY_AFTER;
use reqwest::multipart::{Form, Part};
use reqwest::{Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use url::Url;

use crate::catalog::ModelKey;
use crate::wire::{
    Faces, ImageEmbeddings, Info, Models, Problem, TextEmbeddings, TextEmbeddingsRequest,
    WorkerProblem,
};

/// One image part of a multipart request.
#[derive(Debug, Clone)]
pub struct ImagePart {
    /// The part's file name, e.g. `preview.jpg`.
    pub name: String,
    /// Its content type, e.g. `image/jpeg`.
    pub content_type: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl ImagePart {
    /// An image part named `name` with `content_type`.
    #[must_use]
    pub fn new(name: impl Into<String>, content_type: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            content_type: content_type.into(),
            bytes,
        }
    }
}

/// Why a worker call failed.
#[derive(Debug, thiserror::Error)]
pub enum MlError {
    /// The worker could not be reached or the connection failed.
    #[error("the ML worker did not answer: {0}")]
    Transport(String),
    /// The worker answered with a status outside its contract.
    #[error("the ML worker answered {0}")]
    Unexpected(StatusCode),
    /// The worker answered with one of its problem types.
    #[error("the ML worker answered `{}`", .problem.slug())]
    Worker {
        /// The problem type.
        problem: WorkerProblem,
        /// The HTTP status.
        status: u16,
        /// The delay named by `Retry-After`.
        retry_after: Option<Duration>,
        /// The problem's detail.
        detail: Option<String>,
    },
    /// The worker's body does not match the wire types.
    #[error("the ML worker's answer does not parse: {0}")]
    Decode(String),
    /// The configured URL is not usable.
    #[error("`ml_url` is not a usable URL: {0}")]
    Url(String),
}

/// A client for one worker.
#[derive(Debug, Clone)]
pub struct MlClient {
    /// The worker's base URL, ending in `/`.
    base: Url,
    token: String,
    http: reqwest::Client,
}

impl MlClient {
    /// A client for `base` sending `token` and giving every call `timeout`.
    ///
    /// # Errors
    ///
    /// [`MlError::Url`] for a base that is not an `http`/`https` URL, and
    /// [`MlError::Transport`] when the HTTP client cannot be built.
    pub fn new(base: &str, token: impl Into<String>, timeout: Duration) -> Result<Self, MlError> {
        let mut base = Url::parse(base).map_err(|error| MlError::Url(error.to_string()))?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err(MlError::Url("only http and https are allowed".to_owned()));
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        install_tls_provider();
        let http = reqwest::Client::builder()
            // The token goes to the configured worker only: a redirect could send it
            // somewhere else.
            .redirect(reqwest::redirect::Policy::none())
            .timeout(timeout)
            .build()
            .map_err(|error| MlError::Transport(error.to_string()))?;
        Ok(Self {
            base,
            token: token.into(),
            http,
        })
    }

    /// `GET /healthz`; no token is sent.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn health(&self) -> Result<crate::wire::Health, MlError> {
        self.send(self.http.get(self.url("healthz")?)).await
    }

    /// `GET /readyz`; no token is sent.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn ready(&self) -> Result<crate::wire::Ready, MlError> {
        self.send(self.http.get(self.url("readyz")?)).await
    }

    /// `GET /v1/info`.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn info(&self) -> Result<Info, MlError> {
        self.get("v1/info").await
    }

    /// `GET /v1/models`.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn models(&self) -> Result<Models, MlError> {
        self.get("v1/models").await
    }

    /// `POST /v1/image-embeddings`.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn image_embeddings(
        &self,
        model: &ModelKey,
        images: Vec<ImagePart>,
    ) -> Result<ImageEmbeddings, MlError> {
        let mut form = Form::new().text("model", model.to_string());
        for image in images {
            let part = Part::bytes(image.bytes)
                .file_name(image.name)
                .mime_str(&image.content_type)
                .map_err(|error| MlError::Decode(error.to_string()))?;
            form = form.part("image", part);
        }
        self.post_form("v1/image-embeddings", form).await
    }

    /// `POST /v1/text-embeddings`.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn text_embeddings(
        &self,
        model: &ModelKey,
        texts: &[String],
    ) -> Result<TextEmbeddings, MlError> {
        let body = TextEmbeddingsRequest {
            model: model.clone(),
            texts: texts.to_vec(),
        };
        self.post_json("v1/text-embeddings", &body).await
    }

    /// `POST /v1/faces`.
    ///
    /// # Errors
    ///
    /// What the worker failed with; see [`MlError`].
    pub async fn faces(&self, model: &ModelKey, images: Vec<ImagePart>) -> Result<Faces, MlError> {
        let mut form = Form::new().text("model", model.to_string());
        for image in images {
            let part = Part::bytes(image.bytes)
                .file_name(image.name)
                .mime_str(&image.content_type)
                .map_err(|error| MlError::Decode(error.to_string()))?;
            form = form.part("image", part);
        }
        self.post_form("v1/faces", form).await
    }

    /// A token-bearing `GET` of `path`.
    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, MlError> {
        let request = self.http.get(self.url(path)?).bearer_auth(&self.token);
        self.send(request).await
    }

    /// A token-bearing JSON `POST` of `path`.
    async fn post_json<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, MlError> {
        let request = self
            .http
            .post(self.url(path)?)
            .bearer_auth(&self.token)
            .json(body);
        self.send(request).await
    }

    /// A token-bearing multipart `POST` of `path`.
    async fn post_form<T: DeserializeOwned>(&self, path: &str, form: Form) -> Result<T, MlError> {
        let request = self
            .http
            .post(self.url(path)?)
            .bearer_auth(&self.token)
            .multipart(form);
        self.send(request).await
    }

    /// Sends `request` and decodes the worker's answer or problem.
    async fn send<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, MlError> {
        let response = request
            .send()
            .await
            .map_err(|error| MlError::Transport(error.to_string()))?;
        if response.status().is_success() {
            return response
                .json()
                .await
                .map_err(|error| MlError::Decode(error.to_string()));
        }
        Err(problem(response).await)
    }

    /// The absolute URL of `path`.
    fn url(&self, path: &str) -> Result<Url, MlError> {
        self.base
            .join(path)
            .map_err(|error| MlError::Url(error.to_string()))
    }
}

/// Makes ring the process's TLS provider unless one is installed already: the client's
/// reqwest is built without a provider of its own.
fn install_tls_provider() {
    static PROVIDER: std::sync::Once = std::sync::Once::new();
    PROVIDER.call_once(|| {
        #[expect(
            deprecated,
            reason = "ring, as for the server: aws-lc-rs needs a C toolchain"
        )]
        let provider = rustls::crypto::ring::default_provider();
        // An error means another part of the process installed one first, which is fine.
        let _ = provider.install_default();
    });
}

/// The error a non-success response becomes.
async fn problem(response: Response) -> MlError {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let Ok(problem) = response.json::<Problem>().await else {
        return MlError::Unexpected(status);
    };
    match WorkerProblem::from_type_uri(&problem.type_uri) {
        Some(known) => MlError::Worker {
            problem: known,
            status: status.as_u16(),
            retry_after,
            detail: problem.detail,
        },
        None => MlError::Unexpected(status),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;

    use super::*;

    /// A stub worker answering every request with `response`.
    struct Stub {
        url: String,
        hits: Arc<AtomicUsize>,
    }

    async fn stub(status: u16, headers: &[(&str, &str)], body: &str) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&hits);
        let head: String = headers
            .iter()
            .flat_map(|(name, value)| [*name, ": ", value, "\r\n"])
            .collect();
        let response = format!(
            "HTTP/1.1 {status} X\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut request = [0u8; 8192];
                let _ = stream.read(&mut request).await;
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        Stub {
            url: format!("http://{addr}"),
            hits,
        }
    }

    fn client(url: &str) -> MlClient {
        MlClient::new(
            url,
            "a-token-of-at-least-32-bytes-long",
            Duration::from_secs(5),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn maps_overloaded_with_retry_after() {
        let stub = stub(
            503,
            &[
                ("content-type", "application/problem+json"),
                ("retry-after", "2"),
            ],
            r#"{"type":"urn:stube:problem:ml-worker:overloaded","title":"Overloaded","status":503,"detail":"queue full"}"#,
        )
        .await;

        let error = client(&stub.url).models().await.unwrap_err();

        match error {
            MlError::Worker {
                problem,
                status,
                retry_after,
                detail,
            } => {
                assert_eq!(problem, WorkerProblem::Overloaded);
                assert_eq!(status, 503);
                assert_eq!(retry_after, Some(Duration::from_secs(2)));
                assert_eq!(detail.as_deref(), Some("queue full"));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[tokio::test]
    async fn refuses_redirect() {
        let target = stub(
            200,
            &[("content-type", "application/json")],
            r#"{"models":[]}"#,
        )
        .await;
        let redirect = stub(
            302,
            &[("location", &format!("{}/v1/models", target.url))],
            "",
        )
        .await;

        let error = client(&redirect.url).models().await.unwrap_err();

        assert!(
            matches!(error, MlError::Unexpected(status) if status == StatusCode::FOUND),
            "{error:?}"
        );
        assert_eq!(
            target.hits.load(Ordering::SeqCst),
            0,
            "the redirect was followed"
        );
    }

    #[tokio::test]
    async fn never_sends_token_to_other_host() {
        let target = stub(
            200,
            &[("content-type", "application/json")],
            r#"{"models":[]}"#,
        )
        .await;
        let redirect = stub(
            307,
            &[("location", &format!("{}/v1/models", target.url))],
            "",
        )
        .await;

        let _ = client(&redirect.url).models().await;

        assert_eq!(
            target.hits.load(Ordering::SeqCst),
            0,
            "the token reached another host"
        );
    }
}
