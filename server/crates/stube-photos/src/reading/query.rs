//! The search text as a vector (photo-intelligence design D10), so that a search finds the
//! photos whose vectors are near it.
//!
//! What a person searches for is private: nothing here logs it, and no error carries it.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use stube_ml_proto::client::MlError;
use stube_ml_proto::wire::WorkerProblem;
use stube_sdk::search::{EmbeddingSpace, QueryEmbedder, SearchError};
use stube_sdk::{BoxFuture, ModuleError};
use tokio::time::Instant;

use crate::ml::Worker;

/// How long the worker may take. The search itself gives up after two seconds and drops the
/// call; this ends before, so that the failure is still noted.
const PATIENCE: Duration = Duration::from_millis(1_900);

/// How long the worker is not asked again after it did not answer in time. It may only be busy
/// with photos, which passes soon.
const PAUSE_WHEN_SLOW: Duration = Duration::from_secs(5);

/// How long it is not asked again after any other failure.
const PAUSE_WHEN_BROKEN: Duration = Duration::from_secs(30);

/// How many characters of a text the worker takes.
const MAX_CHARS: usize = 1_000;

/// Asks the photo worker for the vector of a search text.
pub(super) struct Embedder {
    worker: Arc<Worker>,
    space: EmbeddingSpace,
    paused_until: Mutex<Option<Instant>>,
}

/// Why there is no vector.
enum Failure {
    /// The worker does not take this text; it can still take others.
    Text,
    /// The worker does not answer in time.
    Slow,
    /// The worker is gone, not ready or answers something else.
    Broken,
}

impl Embedder {
    pub(super) fn new(worker: Arc<Worker>) -> Result<Self, ModuleError> {
        Ok(Self {
            space: crate::ml::space(worker.model())?,
            worker,
            paused_until: Mutex::default(),
        })
    }

    async fn ask(&self, text: &str) -> Result<Vec<f32>, Failure> {
        let model = self.worker.model();
        let texts = [text.chars().take(MAX_CHARS).collect::<String>()];
        let answer = self.worker.client().text_embeddings(&model.key, &texts);
        let answer = match tokio::time::timeout(PATIENCE, answer).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(MlError::Worker {
                problem: WorkerProblem::Validation | WorkerProblem::PayloadTooLarge,
                ..
            })) => return Err(Failure::Text),
            Ok(Err(_)) => return Err(Failure::Broken),
            Err(_) => return Err(Failure::Slow),
        };
        let mut vectors = answer.embeddings;
        match (vectors.pop(), vectors.is_empty()) {
            (Some(vector), true)
                if answer.model == model.key
                    && vector.len() == model.dimension
                    && vector.iter().all(|value| value.is_finite()) =>
            {
                Ok(vector)
            }
            _ => Err(Failure::Broken),
        }
    }

    fn pause(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.paused_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl QueryEmbedder for Embedder {
    fn space(&self) -> EmbeddingSpace {
        self.space.clone()
    }

    fn embed_query<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<Vec<f32>, SearchError>> {
        Box::pin(async move {
            // The search logs this error, and what the worker answered can repeat the text.
            let unavailable = || SearchError::Storage("ml-unavailable".to_owned());
            if self.pause().is_some_and(|until| Instant::now() < until) {
                return Err(unavailable());
            }
            self.ask(text).await.map_err(|failure| {
                let pause = match failure {
                    Failure::Text => None,
                    Failure::Slow => Some(PAUSE_WHEN_SLOW),
                    Failure::Broken => Some(PAUSE_WHEN_BROKEN),
                };
                if let Some(pause) = pause {
                    *self.pause() = Some(Instant::now() + pause);
                }
                unavailable()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use axum::Json;
    use axum::http::StatusCode;
    use axum::response::{IntoResponse as _, Response};
    use serde_json::{Value, json};
    use stube_ml_proto::catalog::Catalog;
    use stube_ml_proto::testing::{FakeWorker, TOKEN, concept_vector};

    use super::*;
    use crate::PhotosConfig;

    const CALL: &str = "/v1/text-embeddings";
    const SECRET: &str = "Xylophonarzt";

    async fn fake() -> FakeWorker {
        let key = PhotosConfig::default().clip_key().unwrap().unwrap();
        let catalog = Catalog::embedded().unwrap();
        FakeWorker::start(catalog.get(&key).unwrap()).await.unwrap()
    }

    fn embedder(url: &str) -> Embedder {
        let config = PhotosConfig::parse(&json!({"ml_url": url, "ml_token": TOKEN})).unwrap();
        let worker = Worker::from_config(&config).unwrap().unwrap();
        Embedder::new(Arc::new(worker)).unwrap()
    }

    /// A worker that gives every search text `answer`.
    async fn answering(status: StatusCode, answer: Value) -> String {
        let respond = move || {
            let answer = answer.clone();
            async move { (status, Json(answer)).into_response() }
        };
        serve(axum::routing::post(respond)).await
    }

    async fn serve(route: axum::routing::MethodRouter) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new().route(CALL, route);
        tokio::spawn(async move { axum::serve(listener, router).await });
        url
    }

    #[tokio::test]
    async fn a_text_becomes_the_vector_of_what_it_names() {
        let fake = fake().await;
        let vector = embedder(fake.url()).embed_query("Hund").await.unwrap();
        assert_eq!(vector, concept_vector("hund", 512));
    }

    /// How long a search for `Hund` without an answer took.
    async fn fails_after(embedder: &Embedder) -> Duration {
        let started = Instant::now();
        let error = embedder.embed_query("Hund").await.unwrap_err();
        assert!(error.to_string().contains("ml-unavailable"), "{error}");
        started.elapsed()
    }

    // The clock stands still while something runs and jumps to the next timer when nothing does.
    #[tokio::test(start_paused = true)]
    async fn a_worker_that_is_too_slow_is_asked_again_after_five_seconds() {
        let hang = || async { std::future::pending::<Response>().await };
        let embedder = embedder(&serve(axum::routing::post(hang)).await);

        let waited = fails_after(&embedder).await;
        assert!(waited >= PATIENCE, "{waited:?}");
        assert!(waited < Duration::from_secs(2), "{waited:?}");

        tokio::time::advance(Duration::from_millis(4_900)).await;
        assert_eq!(fails_after(&embedder).await, Duration::ZERO);

        tokio::time::advance(Duration::from_millis(100)).await;
        assert!(fails_after(&embedder).await >= PATIENCE, "it is asked");
    }

    #[tokio::test]
    async fn a_worker_that_fails_is_asked_again_after_thirty_seconds() {
        let fake = fake().await;
        let embedder = embedder(fake.url());
        fake.fail_with(Some(WorkerProblem::ModelsLoading));
        embedder.embed_query("Hund").await.unwrap_err();
        fake.fail_with(None);

        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(29)).await;
        embedder.embed_query("Hund").await.unwrap_err();
        assert_eq!(fake.requests(CALL), 1);

        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::time::resume();
        embedder.embed_query("Hund").await.unwrap();
        assert_eq!(fake.requests(CALL), 2);
    }

    #[tokio::test]
    async fn a_refused_text_does_not_stop_other_searches() {
        let fake = fake().await;
        let embedder = embedder(fake.url());
        for problem in [WorkerProblem::Validation, WorkerProblem::PayloadTooLarge] {
            fake.fail_with(Some(problem));
            embedder.embed_query("Hund").await.unwrap_err();
        }
        fake.fail_with(None);

        embedder.embed_query("Hund").await.unwrap();
    }

    #[tokio::test]
    async fn a_long_text_is_cut_to_what_the_worker_takes() {
        let fake = fake().await;
        let vector = embedder(fake.url()).embed_query(&"ä".repeat(1_001)).await;
        assert_eq!(vector.unwrap(), concept_vector(&"ä".repeat(1_000), 512));
    }

    #[tokio::test]
    async fn an_answer_that_does_not_fit_is_a_failure() {
        let vector = vec![1.0; 512];
        for answer in [
            json!({"model": "clip-xlmr-b32@2", "embeddings": [vector]}),
            json!({"model": "clip-xlmr-b32@1", "embeddings": [[1.0]]}),
            json!({"model": "clip-xlmr-b32@1", "embeddings": []}),
            json!({"model": "clip-xlmr-b32@1", "embeddings": [vector, vector]}),
        ] {
            let url = answering(StatusCode::OK, answer).await;
            embedder(&url).embed_query("Hund").await.unwrap_err();
        }
    }

    #[tokio::test]
    async fn an_error_that_echoes_the_search_text_does_not_carry_it() {
        let problem = json!({"type": WorkerProblem::Internal.type_uri(), "title": SECRET,
                             "status": 500, "detail": SECRET});
        for (status, answer) in [
            (StatusCode::INTERNAL_SERVER_ERROR, problem),
            (StatusCode::BAD_GATEWAY, json!(SECRET)),
            (StatusCode::OK, json!({"model": SECRET, "embeddings": []})),
            (StatusCode::OK, json!(SECRET)),
        ] {
            let url = answering(status, answer).await;
            let error = embedder(&url).embed_query(SECRET).await.unwrap_err();
            assert_eq!(error, SearchError::Storage("ml-unavailable".to_owned()));
        }
    }
}
