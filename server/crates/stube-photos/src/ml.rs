//! The photo worker as Photos reaches it (photo-intelligence design D9): the client from the
//! configuration, and whether the worker serves the model the configuration names.

use std::time::Duration;

use stube_ml_proto::catalog::{Catalog, CatalogEntry, ModelKey, Task};
use stube_ml_proto::client::{ImagePart, MlClient, MlError};
use stube_ml_proto::wire::{API_VERSION, Face, FaceResult, ImageError, ImageResult, Info};
use stube_sdk::ModuleError;
use stube_sdk::search::EmbeddingSpace;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::PhotosConfig;

/// How long an answer about the worker's state is used again.
const STATE_AGE: Duration = Duration::from_secs(30);

/// How long the worker may take to say how it is.
const STATE_TIMEOUT: Duration = Duration::from_secs(2);

/// The search space of the vectors that `model` makes; a new version is another space.
pub(crate) fn space_name(model: &ModelKey) -> String {
    format!("photos-{}-v{}", model.id(), model.version())
}

/// The search space of each model photos can be read with.
pub(crate) fn spaces() -> Result<Vec<EmbeddingSpace>, ModuleError> {
    let failed = |error: &dyn std::fmt::Display| ModuleError(error.to_string());
    let catalog = Catalog::embedded().map_err(|error| failed(&error))?;
    PhotosConfig::clip_keys()
        .map(|key| {
            let key: ModelKey = key.parse().map_err(|error| failed(&error))?;
            let model = catalog
                .get(&key)
                .ok_or_else(|| failed(&format!("the catalog has no model {key}")))?;
            space(model)
        })
        .collect()
}

/// The search space of the vectors that `model` makes.
pub(crate) fn space(model: &CatalogEntry) -> Result<EmbeddingSpace, ModuleError> {
    let key = &model.key;
    let dimension =
        u32::try_from(model.dimension).map_err(|error| ModuleError(error.to_string()))?;
    let limit = model
        .max_distance
        .ok_or_else(|| ModuleError(format!("the catalog has no distance limit for {key}")))?;
    Ok(EmbeddingSpace::new(space_name(key), dimension, limit))
}

/// A PNG of one grey pixel, which a worker that works can read.
const DOT: &[u8] = b"\
    \x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\
    \x00\x00\x00\x01\x08\x02\x00\x00\x00\x90wS\xde\x00\x00\x00\x0cIDA\
    Tx\xdachhh\x00\x00\x03\x04\x01\x81u.\x01\xbc\x00\x00\x00\
    \x00IEND\xaeB`\x82";

/// How the configured worker is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerState {
    /// It serves the configured model.
    Ready,
    /// It answers, but it cannot be used: it is still loading, it has another model or other
    /// files of it, or it refuses the token.
    Degraded,
    /// It does not answer.
    Unreachable,
}

/// What a model found in one picture.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Found {
    /// What the picture shows, for the search.
    Vector(Vec<f32>),
    /// The faces in it.
    Faces(Vec<Face>),
}

/// The configured photo worker with one of its models.
#[derive(Debug)]
pub struct Worker {
    client: MlClient,
    model: CatalogEntry,
    state: Mutex<Option<(Instant, WorkerState)>>,
}

impl Worker {
    /// The worker that `config` names with the model of the search by content, or `None` when
    /// it is not to be used for that.
    ///
    /// # Errors
    ///
    /// An address or a model that cannot be used.
    pub fn for_search(config: &PhotosConfig) -> Result<Option<Self>, ModuleError> {
        Self::with_model(config, config.clip_key()?)
    }

    /// The same with the model that finds faces.
    ///
    /// # Errors
    ///
    /// As [`Self::for_search`].
    pub fn for_faces(config: &PhotosConfig) -> Result<Option<Self>, ModuleError> {
        Self::with_model(config, config.face_key()?)
    }

    fn with_model(
        config: &PhotosConfig,
        key: Option<ModelKey>,
    ) -> Result<Option<Self>, ModuleError> {
        let (Some(url), Some(key)) = (&config.ml_url, key) else {
            return Ok(None);
        };
        let failed = |error: &dyn std::fmt::Display| ModuleError(error.to_string());
        let model = Catalog::embedded()
            .map_err(|error| failed(&error))?
            .get(&key)
            .cloned()
            .ok_or_else(|| failed(&format!("the catalog has no model {key}")))?;
        let token = config.ml_token.as_ref().map_or("", |token| token.expose());
        let client =
            MlClient::new(url, token, config.ml_timeout).map_err(|error| failed(&error))?;
        Ok(Some(Self {
            client,
            model,
            state: Mutex::new(None),
        }))
    }

    /// The client that calls the worker.
    #[must_use]
    pub const fn client(&self) -> &MlClient {
        &self.client
    }

    /// The model photos are read with.
    #[must_use]
    pub const fn model(&self) -> &CatalogEntry {
        &self.model
    }

    /// How the worker is, or was at most 30 seconds ago. Callers at the same time share one look.
    pub async fn state(&self) -> WorkerState {
        let mut last = self.state.lock().await;
        if let Some((at, state)) = *last
            && at.elapsed() < STATE_AGE
        {
            return state;
        }
        let state = self.look_in_time().await;
        *last = Some((Instant::now(), state));
        state
    }

    async fn look_in_time(&self) -> WorkerState {
        tokio::time::timeout(STATE_TIMEOUT, self.look())
            .await
            .unwrap_or(WorkerState::Unreachable)
    }

    /// Whether the worker is ready now and reads a picture that is certainly good.
    pub(crate) async fn works(&self) -> bool {
        if self.look_in_time().await != WorkerState::Ready {
            return false;
        }
        let dot = ImagePart::new("dot.png", "image/png", DOT.to_vec());
        let read = self.read(vec![dot]).await;
        matches!(read.as_ref().map(Option::as_deref), Ok(Some([Ok(_)])))
    }

    /// Asks the worker about `pictures`. `None` when its answer has not one usable result of
    /// this model for each of them.
    ///
    /// # Errors
    ///
    /// The worker's failure to answer.
    pub(crate) async fn read(
        &self,
        pictures: Vec<ImagePart>,
    ) -> Result<Option<Vec<Result<Found, ImageError>>>, MlError> {
        let asked = pictures.len();
        let key = &self.model.key;
        let (model, results): (_, Vec<_>) = match self.model.task {
            Task::ImageText => {
                let answer = self.client.image_embeddings(key, pictures).await?;
                let results = answer.results.into_iter().map(|result| match result {
                    ImageResult::Embedding { embedding } => Ok(Found::Vector(embedding)),
                    ImageResult::Failed { error } => Err(error),
                });
                (answer.model, results.collect())
            }
            Task::Face => {
                let answer = self.client.faces(key, pictures).await?;
                let results = answer.results.into_iter().map(|result| match result {
                    FaceResult::Faces { faces, .. } => Ok(Found::Faces(faces)),
                    FaceResult::Failed { error } => Err(error),
                });
                (answer.model, results.collect())
            }
        };
        let fits = model == *key
            && results.len() == asked
            && results.iter().flatten().all(|found| self.is_usable(found));
        Ok(fits.then_some(results))
    }

    fn is_usable(&self, found: &Found) -> bool {
        let is_vector = |vector: &[f32]| {
            vector.len() == self.model.dimension && vector.iter().all(|value| value.is_finite())
        };
        // Rounding may put an edge just outside the picture.
        let is_part = |value: f32| (-0.001..=1.001).contains(&value);
        match found {
            Found::Vector(vector) => is_vector(vector),
            Found::Faces(faces) => faces.iter().all(|face| {
                let [x, y, width, height] = face.box_;
                is_vector(&face.embedding)
                    && [x, y, x + width, y + height].into_iter().all(is_part)
                    && width > 0.0
                    && height > 0.0
                    && face.landmarks.iter().flatten().copied().all(is_part)
                    && [face.score, face.quality].into_iter().all(is_part)
            }),
        }
    }

    async fn look(&self) -> WorkerState {
        let served = async {
            let info = self.client.info().await?;
            // The worker names its models before it has loaded them.
            self.client.ready().await?;
            Ok::<_, MlError>(self.is_served(&info))
        };
        match served.await {
            Ok(true) => WorkerState::Ready,
            Err(MlError::Transport(_)) => WorkerState::Unreachable,
            Ok(false) | Err(_) => WorkerState::Degraded,
        }
    }

    /// Whether the worker has exactly the files the vectors of this model are made with, in any
    /// order. Its settings can name the model twice; then this holds for each mention.
    fn is_served(&self, info: &Info) -> bool {
        let mut known: Vec<_> = (self.model.files.iter())
            .map(|f| (&f.name, &f.sha256))
            .collect();
        known.sort_unstable();
        let mut named = (info.models.iter())
            .filter(|served| served.key == self.model.key)
            .map(|served| {
                let mut files: Vec<_> = served.files.iter().map(|f| (&f.name, &f.sha256)).collect();
                files.sort_unstable();
                files == known
            })
            .peekable();
        info.api_version == API_VERSION && named.peek().is_some() && named.all(|same| same)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_ml_proto::client::ImagePart;
    use stube_ml_proto::testing::{FakeWorker, TOKEN, concept_vector, tagged, with_faces};
    use stube_ml_proto::wire::{ImageError, ImageResult, WorkerProblem};

    use super::*;

    const PICTURE: &[u8] = b"\xff\xd8\xff synthetic";

    fn configured(url: &str, token: &str) -> Worker {
        let section = json!({"ml_url": url, "ml_token": token});
        let config = PhotosConfig::parse(&section).unwrap();
        config.validate().unwrap();
        Worker::for_search(&config).unwrap().unwrap()
    }

    async fn fake() -> (FakeWorker, Worker) {
        let catalog = Catalog::embedded().unwrap();
        let key = PhotosConfig::default().clip_key().unwrap().unwrap();
        let fake = FakeWorker::start(catalog.get(&key).unwrap()).await.unwrap();
        let worker = configured(fake.url(), TOKEN);
        (fake, worker)
    }

    async fn faces() -> (FakeWorker, Worker) {
        let catalog = Catalog::embedded().unwrap();
        let key = PhotosConfig::default().face_key().unwrap().unwrap();
        let fake = FakeWorker::start(catalog.get(&key).unwrap()).await.unwrap();
        let section = json!({"ml_url": fake.url(), "ml_token": TOKEN, "clip_model": "none"});
        let config = PhotosConfig::parse(&section).unwrap();
        assert!(Worker::for_search(&config).unwrap().is_none());
        let worker = Worker::for_faces(&config).unwrap().unwrap();
        (fake, worker)
    }

    fn preview(bytes: Vec<u8>) -> ImagePart {
        ImagePart::new("preview.jpg", "image/jpeg", bytes)
    }

    #[tokio::test]
    async fn faces_alone_are_a_worker() {
        let (_fake, worker) = faces().await;

        assert_eq!(worker.state().await, WorkerState::Ready);
        assert!(worker.works().await);
    }

    #[tokio::test]
    async fn the_faces_of_each_picture_are_told_apart() {
        let (_fake, worker) = faces().await;
        let anna = ("Anna", [0.1, 0.2, 0.3, 0.4]);
        let ben = ("Ben", [0.5, 0.2, 0.3, 0.4]);
        let pictures = vec![
            preview(with_faces(PICTURE, &[anna, ben])),
            preview(PICTURE.to_vec()),
            preview(b"no picture".to_vec()),
        ];

        let read = worker.read(pictures).await.unwrap().unwrap();

        let [Ok(Found::Faces(both)), Ok(Found::Faces(none)), Err(error)] = &read[..] else {
            panic!("{read:?}");
        };
        let found: Vec<_> = both.iter().map(|f| (f.box_, f.embedding.clone())).collect();
        let expected = [anna, ben].map(|(name, at)| (at, concept_vector(name, 128)));
        assert_eq!(found, expected);
        assert_eq!(none.as_slice(), []);
        assert_eq!(*error, ImageError::Invalid);
    }

    /// The database would keep such a face for good, and comparing it finds nobody.
    #[tokio::test]
    async fn an_answer_with_an_unusable_face_does_not_fit() {
        let catalog = Catalog::embedded().unwrap();
        let key = PhotosConfig::default().face_key().unwrap().unwrap();
        let mut other = catalog.get(&key).unwrap().clone();
        other.dimension = 3;
        for (model, at) in [
            (other, [0.1, 0.1, 0.2, 0.2]),
            (catalog.get(&key).unwrap().clone(), [0.9, 0.1, 0.2, 0.2]),
        ] {
            let fake = FakeWorker::start(&model).await.unwrap();
            let section = json!({"ml_url": fake.url(), "ml_token": TOKEN});
            let config = PhotosConfig::parse(&section).unwrap();
            let worker = Worker::for_faces(&config).unwrap().unwrap();

            let picture = preview(with_faces(PICTURE, &[("Anna", at)]));

            assert_eq!(worker.read(vec![picture]).await.unwrap(), None);
        }
    }

    async fn after(age: Duration) {
        tokio::time::pause();
        tokio::time::advance(age).await;
        tokio::time::resume();
    }

    #[test]
    fn no_address_or_no_model_is_no_worker() {
        for section in [
            json!({}),
            json!({"ml_url": "", "ml_token": TOKEN}),
            json!({"ml_url": "http://ml:8091", "ml_token": TOKEN, "clip_model": "none"}),
        ] {
            let config = PhotosConfig::parse(&section).unwrap();
            assert!(Worker::for_search(&config).unwrap().is_none(), "{section}");
        }
    }

    #[tokio::test]
    async fn fake_worker_embeds_tagged_fixture_deterministically() {
        let (_fake, worker) = fake().await;
        let model = worker.model();
        let hund = ["hund".to_owned()];
        let part = |bytes: Vec<u8>| ImagePart::new("preview.jpg", "image/jpeg", bytes);
        let images = vec![
            part(tagged(PICTURE, "Hund")),
            part(PICTURE.to_vec()),
            part(b"no picture".to_vec()),
        ];

        let first = worker.client().image_embeddings(&model.key, images.clone());
        let first = first.await.unwrap();
        let again = worker.client().image_embeddings(&model.key, images);
        let texts = worker.client().text_embeddings(&model.key, &hund);

        assert_eq!(first, again.await.unwrap());
        let dog = concept_vector("Hund", model.dimension);
        assert_eq!(texts.await.unwrap().embeddings, std::slice::from_ref(&dog));
        let [
            ImageResult::Embedding { embedding: tagged },
            ImageResult::Embedding { embedding: other },
            ImageResult::Failed { error },
        ] = &first.results[..]
        else {
            panic!("{first:?}");
        };
        assert_eq!(tagged, &dog);
        assert_eq!(*error, ImageError::Invalid);
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        assert!((dot(&dog, &dog) - 1.0).abs() < 1e-4);
        assert!(
            dot(&dog, other).abs() < 0.3,
            "unrelated pictures are far apart"
        );
    }

    #[tokio::test]
    async fn other_model_version_is_degraded() {
        let changes: [fn(&mut Info); 7] = [
            |info| info.models[0].key = "clip-xlmr-b32@2".parse().unwrap(),
            |info| info.models[0].files[0].sha256 = "0".repeat(64),
            |info| {
                let mut extra = info.models[0].files[0].clone();
                extra.name = "extra.onnx".to_owned();
                info.models[0].files.push(extra);
            },
            |info| {
                let mut conflicting = info.models[0].files[0].clone();
                conflicting.sha256 = "0".repeat(64);
                info.models[0].files.push(conflicting);
            },
            |info| {
                let mut conflicting = info.models[0].clone();
                conflicting.files[0].sha256 = "0".repeat(64);
                info.models.push(conflicting);
            },
            |info| info.models.clear(),
            |info| info.api_version += 1,
        ];
        for change in changes {
            let (fake, worker) = fake().await;
            fake.change_info(change);
            assert_eq!(worker.state().await, WorkerState::Degraded);
        }
    }

    #[tokio::test]
    async fn a_worker_set_to_the_model_twice_is_ready() {
        let (fake, worker) = fake().await;
        fake.change_info(|info| info.models.push(info.models[0].clone()));
        assert_eq!(worker.state().await, WorkerState::Ready);
    }

    #[tokio::test]
    async fn the_order_of_the_files_does_not_matter() {
        let (fake, worker) = fake().await;
        fake.change_info(|info| {
            assert!(info.models[0].files.len() > 1);
            info.models[0].files.reverse();
        });
        assert_eq!(worker.state().await, WorkerState::Ready);
    }

    #[tokio::test]
    async fn a_worker_that_answers_but_cannot_work_is_degraded() {
        let (fake, worker) = fake().await;
        fake.fail_with(Some(WorkerProblem::ModelsLoading));
        assert_eq!(worker.state().await, WorkerState::Degraded);

        fake.fail_with(None);
        let stranger = configured(fake.url(), &TOKEN.replace('a', "b"));
        assert_eq!(stranger.state().await, WorkerState::Degraded);
    }

    #[tokio::test]
    async fn a_worker_works_when_it_reads_a_picture() {
        let (fake, worker) = fake().await;
        assert!(worker.works().await);

        fake.break_at("", &[]);
        assert_eq!(worker.state().await, WorkerState::Ready);
        assert!(!worker.works().await);

        drop(fake);
        assert!(!worker.works().await, "it looks again each time");
    }

    #[tokio::test]
    async fn a_worker_that_calls_a_good_picture_invalid_does_not_work() {
        let (fake, worker) = fake().await;
        fake.read_nothing();

        assert_eq!(worker.state().await, WorkerState::Ready);
        assert!(!worker.works().await);
    }

    #[tokio::test]
    async fn the_state_is_looked_up_again_after_30_seconds() {
        let (fake, worker) = fake().await;
        assert_eq!(worker.state().await, WorkerState::Ready);
        drop(fake);

        after(Duration::from_secs(29)).await;
        assert_eq!(worker.state().await, WorkerState::Ready);
        after(Duration::from_secs(1)).await;
        assert_eq!(worker.state().await, WorkerState::Unreachable);
    }

    #[tokio::test]
    async fn callers_at_the_same_time_share_one_look() {
        let (fake, worker) = fake().await;

        let states = futures_util::future::join_all((0..8).map(|_| worker.state())).await;

        assert_eq!(states, [WorkerState::Ready; 8]);
        assert_eq!(fake.requests("/v1/info"), 1);
    }

    #[tokio::test]
    async fn a_silent_worker_is_unreachable_after_two_seconds() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let worker = configured(&format!("http://{}", listener.local_addr().unwrap()), TOKEN);

        let started = std::time::Instant::now();
        assert_eq!(worker.state().await, WorkerState::Unreachable);

        assert!(started.elapsed() < Duration::from_secs(4));
    }
}
