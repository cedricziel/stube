//! The upload fixture of this crate's unit tests.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Extension;
use axum::extract::{FromRequestParts, Path};
use http::{HeaderMap, HeaderValue, Request, StatusCode};
use object_store::ObjectStore;
use object_store::memory::InMemory;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
use stube_sdk::{AccountId, HouseholdId, HouseholdTx, Principal, TxScope};
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::backend::Backend;
use crate::config::BlobsConfig;
use crate::staging::staging_path;
use crate::store::{BlobStore, StoreSettings};
use crate::upload::Creation;

/// The headers of an append at `offset`.
pub(crate) fn append_headers(offset: u64, complete: bool) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "content-type",
        HeaderValue::from_static(crate::append::PARTIAL_UPLOAD),
    );
    headers.insert("upload-offset", HeaderValue::from(offset));
    headers.insert(
        "upload-complete",
        HeaderValue::from_static(if complete { "?1" } else { "?0" }),
    );
    headers
}

pub(crate) struct Fixture {
    pub(crate) db: TestDb,
    pub(crate) store: BlobStore,
    pub(crate) handle: BlobsApiHandle,
    pub(crate) household: HouseholdId,
    pub(crate) account: AccountId,
    _staging: tempfile::TempDir,
}

impl Fixture {
    pub(crate) async fn new() -> Self {
        Self::over(Arc::new(InMemory::new())).await
    }

    /// A fixture whose objects go to `objects`.
    pub(crate) async fn over(objects: Arc<dyn ObjectStore>) -> Self {
        Self::with_backend(objects, |backend| backend).await
    }

    /// A fixture whose backend is what `configure` makes of the plain one.
    pub(crate) async fn with_backend(
        objects: Arc<dyn ObjectStore>,
        configure: impl FnOnce(Backend) -> Backend,
    ) -> Self {
        let db = TestDb::new().await.unwrap();
        migrate(db.db(), &[stube_db::core_migrations(), crate::migrations()])
            .await
            .unwrap();
        let staging = tempfile::tempdir().unwrap();
        let store = BlobStore::new(
            db.db().clone(),
            configure(Backend::from_parts(objects, staging.path().to_owned())),
            StoreSettings::from(&BlobsConfig::default()),
        );
        let handle = BlobsApiHandle::default();
        handle.set(store.clone());
        let household = Self::household(&db, "Home").await;
        Self {
            db,
            store,
            handle,
            household,
            account: AccountId::new(),
            _staging: staging,
        }
    }

    pub(crate) async fn household(db: &TestDb, name: &str) -> HouseholdId {
        Households::new(db.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    pub(crate) async fn tx(&self, household: HouseholdId) -> HouseholdTx {
        let scope = TxScope::for_job(household, "core.blobs.test");
        self.store.begin(&scope).await.unwrap()
    }

    /// An open upload of `length` bytes in `household`, with `staged` on disk.
    pub(crate) async fn open(&self, household: HouseholdId, length: u64, staged: &[u8]) -> Uuid {
        self.open_with(household, Some(length), staged).await
    }

    /// [`Fixture::open`] for a length that may be unknown.
    pub(crate) async fn open_with(
        &self,
        household: HouseholdId,
        length: Option<u64>,
        staged: &[u8],
    ) -> Uuid {
        let creation = Creation {
            complete: false,
            length,
            media_type: None,
            idempotency: None,
        };
        let scope = TxScope::for_job(household, "core.blobs.test");
        let inserted = self
            .store
            .insert_upload(
                &scope,
                self.account,
                "client",
                &creation,
                length.unwrap_or(0),
                &[0],
            )
            .await
            .unwrap();
        let crate::upload::Inserted::Fresh(upload) = inserted else {
            panic!("the upload already existed");
        };
        let path = self.staged(household, upload.id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, staged).unwrap();
        upload.id
    }

    pub(crate) fn staged(&self, household: HouseholdId, id: Uuid) -> PathBuf {
        staging_path(self.store.backend().staging_dir(), household, id)
    }

    /// Makes the household's upload `id` look untouched for 25 hours.
    pub(crate) async fn age(&self, id: Uuid) {
        let mut tx = self.tx(self.household).await;
        sqlx::query(
            "UPDATE core.uploads SET last_activity_at = now() - interval '25 hours' \
             WHERE id = $1",
        )
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    pub(crate) async fn state(&self, household: HouseholdId, id: Uuid) -> String {
        let mut tx = self.tx(household).await;
        sqlx::query_scalar("SELECT state FROM core.uploads WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    /// What `household` and the account in it have reserved.
    pub(crate) async fn reserved(&self, household: HouseholdId) -> Vec<i64> {
        let mut tx = self.tx(household).await;
        sqlx::query_scalar(
            "SELECT reserved_bytes FROM core.storage_usage ORDER BY account_id NULLS FIRST",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }

    pub(crate) async fn principal(&self) -> HouseholdPrincipal {
        let scopes: Scopes = ["core:read", "core:write"].into_iter().collect();
        let principal = Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
            .with_account_id(self.account)
            .with_household_id(self.household);
        let (mut parts, ()) = Request::new(()).into_parts();
        parts.extensions.insert(principal);
        HouseholdPrincipal::from_request_parts(&mut parts, &())
            .await
            .unwrap()
    }

    pub(crate) async fn head(&self, id: Uuid) -> StatusCode {
        crate::upload::head(
            Extension(self.handle.clone()),
            self.principal().await,
            Path(id.to_string()),
        )
        .await
        .map_or_else(|problem| problem.status(), |response| response.status())
    }
}
