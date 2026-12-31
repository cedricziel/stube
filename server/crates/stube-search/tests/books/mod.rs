//! A module `books` whose books have no access rule of their own: the shelf decides. Beside
//! them it has notes, which every member sees, and cards, which only their owner sees. It runs
//! on the real authorization engine and database.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_jobs::KindRegistry;
use stube_sdk::authz::{Authz, AuthzTypeDef, ObjectRef, SubjectRef, SubjectType};
use stube_sdk::authz::{TupleKey, TupleWrite};
use stube_sdk::contributions::{self, Validators};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::{JobControl, JobCtx, JobError, JobHandler, JobId, JobKind, JobOutcome};
use stube_sdk::principal::Role;
use stube_sdk::search::*;
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::*;
use stube_search::{ApiHandle, QueryEmbedderValidator, SEARCH_INDEX_JOB, SearchService};
use uuid::Uuid;

pub(crate) const BOOK: &str = "books/book";
pub(crate) const NOTE: &str = "books/note";
pub(crate) const CARD: &str = "books/card";
const SPACE: &str = "words";

struct Books {
    /// The collection types that the source of books names.
    audience: Vec<&'static str>,
}

struct NoDocuments;

impl DocumentSource for NoDocuments {
    fn page<'a>(
        &'a self,
        _: &'a TxScope,
        _: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async { Ok(DocumentPage::new(Vec::new(), None)) })
    }
}

/// Answers for every ID it is asked for, so that only the core hides anything.
struct Summaries(&'static str);

impl SearchSummaries for Summaries {
    fn object_type(&self) -> &'static str {
        self.0
    }

    fn summaries<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        let summary = |id: &GlobalId| ObjectSummary::new(id.clone(), self.0, "", "note", at(0), "");
        Box::pin(async move { Ok(ids.iter().map(summary).collect()) })
    }
}

/// Every text means the same.
struct Embedder;

impl QueryEmbedder for Embedder {
    fn space(&self) -> EmbeddingSpace {
        EmbeddingSpace::new(SPACE, 2, 0.5)
    }

    fn embed_query<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<f32>, SearchError>> {
        Box::pin(async { Ok(vec![1.0, 0.0]) })
    }
}

fn types() -> [AuthzTypeDef; 4] {
    let owned = |name| {
        AuthzTypeDef::new(name)
            .relation("owner", [SubjectType::ACCOUNT])
            .permission("view", ["owner"])
            .visibility("view")
    };
    let note = AuthzTypeDef::new("note").permission("view", ["household:edit"]);
    [
        owned("shelf"),
        owned("box"),
        owned("card"),
        note.visibility("view"),
    ]
}

impl Module for Books {
    fn manifest(&self) -> Manifest {
        Manifest::new("books", "0.1.0")
            .contract("^1.28")
            .capabilities(&[Capability::Search, Capability::Authz])
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        for name in [BOOK, NOTE, CARD] {
            let source = SearchSource::new(name, Arc::new(NoDocuments))
                .space(Embedder.space())
                .summaries(Arc::new(Summaries(name)));
            c.add(if name == BOOK {
                source.audience(self.audience.clone())
            } else {
                source
            });
        }
        c.add::<Box<dyn QueryEmbedder>>(Box::new(Embedder));
        Ok(())
    }
}

struct On;

impl HouseholdModules for On {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::from(["books".to_owned()])) })
    }
}

/// Cursors that anyone can read, so that a test can compare them.
struct PlainCursors;

impl Cursors for PlainCursors {
    fn seal(
        &self,
        _: &Principal,
        _: &str,
        _: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, Problem> {
        Ok(keyset.to_string())
    }

    fn open(
        &self,
        _: &Principal,
        _: &str,
        _: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, Problem> {
        Ok(serde_json::from_str(cursor).unwrap())
    }
}

#[derive(Debug)]
struct Idle;

impl JobHandler for Idle {
    fn run(&self, _: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

impl JobControl for Idle {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

pub(crate) fn at(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap() + Duration::seconds(seconds)
}

pub(crate) fn id(kind: &str, object: Uuid) -> GlobalId {
    let (module, name) = kind.split_once('/').unwrap();
    GlobalId::from_parts(module, name, object).unwrap()
}

/// A document at revision 1, `age` seconds old, with a facet and a vector.
pub(crate) fn document(kind: &str, title: &str, age: i64) -> IndexDocument {
    let body = format!("The body says {title} too.");
    IndexDocument::new(id(kind, Uuid::now_v7()), 1, title, body, at(0), at(-age))
        .facet(Facet::new("title", [title]))
        .embedding(Embedding::new(SPACE, vec![1.0, 0.0]))
}

pub(crate) struct Library {
    pub(crate) db: TestDb,
    pub(crate) home: HouseholdId,
    pub(crate) search: SearchService,
    authz: Arc<dyn Authz>,
}

impl Library {
    pub(crate) async fn open(audience: &[&'static str]) -> Self {
        let db = TestDb::with_max_connections(6).await.unwrap();
        let sources = [
            stube_db::core_migrations(),
            stube_jobs::migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_search::migrations(),
        ];
        migrate(db.db(), &sources).await.unwrap();
        let home = Households::new(db.db().clone()).create("Home").await;
        let (search, authz) = Self::service(&db, audience);
        Self {
            home: home.unwrap().id,
            db,
            search,
            authz,
        }
    }

    /// The same library after an upgrade whose source of books names `audience`.
    pub(crate) fn upgrade(&mut self, audience: &[&'static str]) {
        self.search = Self::service(&self.db, audience).0;
    }

    fn service(db: &TestDb, audience: &[&'static str]) -> (SearchService, Arc<dyn Authz>) {
        let books = Books {
            audience: audience.to_vec(),
        };
        let manifest = books.manifest();
        let core = stube_authz::builtins::builtins();
        let own = types();
        let defs = core.iter().map(|def| ("core", def));
        let defs = defs.chain(own.iter().map(|def| ("books", def)));
        let schema = Arc::new(stube_authz::schema::compile(defs).unwrap());
        let engine = stube_authz::engine::Engine::new(schema).with_cursors(Arc::new(PlainCursors));
        let authz: Arc<dyn Authz> =
            Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine), "books"));

        let mut registry = Registry::default();
        registry.register(Box::new(books)).unwrap();
        registry.provide(Capability::Search);
        registry.provide(Capability::Authz);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        validators
            .register::<Box<dyn QueryEmbedder>>(Box::new(QueryEmbedderValidator))
            .unwrap();
        let collected = contributions::collect(&order, &validators).unwrap();
        let contributed = Arc::new(collected.contributions);

        let mut kinds = KindRegistry::from_contributions(&contributed, |_| true);
        kinds.register(CORE_ID, JobKind::new(SEARCH_INDEX_JOB, Arc::new(Idle)));
        let metrics = SharedMetrics::default();
        let mut config = stube_search::SearchConfig::default();
        config.post_filter_floor_ms = 0;
        config.semantic_floor_ms = 0;
        let search = SearchService::new(
            db.db().clone(),
            Arc::new(kinds),
            &contributed,
            &metrics,
            &config,
            Arc::clone(&authz),
            Arc::new(On),
        )
        .with_query_services(contributed, Arc::new(PlainCursors));
        let metrics = ModuleMetrics::new("books", Arc::new(metrics));
        let ctx = ModuleCtxBuilder::new(&manifest, ().into(), metrics)
            .service::<ApiHandle>(Capability::Search, Arc::new(ApiHandle::default()))
            .service::<dyn Authz>(Capability::Authz, Arc::clone(&authz))
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(On))
            .cursors(Arc::new(PlainCursors))
            .build()
            .unwrap();
        search.register_context(&ctx);
        (search, authz)
    }

    /// A member of the household, with every right of an administrator in their token.
    pub(crate) async fn person(&self, role: Role) -> Principal {
        let account = AccountId::new();
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, instance_admin, \
             created_at) VALUES ($1, 'person', $2, 'Person', true, now())",
        )
        .bind(account)
        .bind(account.uuid().simple().to_string())
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(self.home)
        .bind(account)
        .bind(if role == Role::Owner {
            "owner"
        } else {
            "member"
        })
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let scopes = ["core:read", "core:admin", "instance:admin", "books:read"];
        Principal::mint(
            PrincipalKind::User,
            Jti::new("session"),
            Scopes::from_iter(scopes),
        )
        .with_account_id(account)
        .with_household_id(self.home)
        .with_membership_role(role)
    }

    pub(crate) async fn begin(&self) -> HouseholdTx {
        ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "books.test"))
            .await
            .unwrap()
    }

    /// Makes `objects` of type `kind` belong to `owner`.
    pub(crate) async fn give(&self, owner: &Principal, kind: &str, objects: &[Uuid]) {
        let subject = SubjectRef::new("core/account", owner.account_id().unwrap().uuid());
        for chunk in objects.chunks(100) {
            let add: Vec<_> = chunk
                .iter()
                .map(|object| ObjectRef::new(kind, *object))
                .map(|object| TupleKey::new(object, "owner", subject.clone()))
                .map(TupleWrite::permanent)
                .collect();
            let mut tx = self.begin().await;
            self.authz.write(&mut tx, owner, &add, &[]).await.unwrap();
            tx.commit().await.unwrap();
        }
    }

    /// A new collection of type `kind` that belongs to `owner`.
    pub(crate) async fn collection(&self, owner: &Principal, kind: &str) -> GlobalId {
        let object = Uuid::now_v7();
        self.give(owner, kind, &[object]).await;
        id(kind, object)
    }

    /// Submits `documents` in one transaction, as a module does when a person saves.
    pub(crate) async fn save(&self, documents: impl IntoIterator<Item = IndexDocument>) {
        let mut tx = self.begin().await;
        for document in documents {
            self.search.index(&mut tx, document).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    pub(crate) async fn drain(&self) -> JobOutcome {
        let household = Some(self.home);
        let ctx = JobCtx::new(JobId::new(), SEARCH_INDEX_JOB, household, 1, Arc::new(Idle));
        self.search.drain(ctx).await
    }

    /// Saves and indexes.
    pub(crate) async fn put(&self, documents: impl IntoIterator<Item = IndexDocument>) {
        self.save(documents).await;
        assert_eq!(self.drain().await, JobOutcome::Done);
    }

    pub(crate) async fn remove_collection(&self, collection: &GlobalId) {
        let mut tx = self.begin().await;
        let removed = self.search.remove_audience(&mut tx, collection).await;
        removed.unwrap();
        tx.commit().await.unwrap();
    }

    /// Waits until `count` connections to this database wait for a lock.
    pub(crate) async fn until_blocked(&self, count: i64) {
        loop {
            let blocked: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(self.db.db().pool())
            .await
            .unwrap();
            if blocked >= count {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    pub(crate) async fn page(&self, who: &Principal, query: &SearchQuery) -> SearchPage {
        self.search.query(who, query.clone()).await.unwrap()
    }

    /// The IDs that `who` finds for `text`, in order.
    pub(crate) async fn found(&self, who: &Principal, text: &str) -> Vec<GlobalId> {
        let page = self.page(who, &SearchQuery::new(text)).await;
        page.items.into_iter().map(|hit| hit.id).collect()
    }

    /// The rows of each search table that can hold words, vectors or work.
    pub(crate) async fn rows(&self) -> BTreeMap<&'static str, i64> {
        let mut tx = self.begin().await;
        let mut rows = BTreeMap::new();
        for (name, sql) in [
            ("documents", "SELECT count(*) FROM core.search_documents"),
            ("vectors", "SELECT count(*) FROM core.search_embeddings"),
            ("waiting", "SELECT count(*) FROM core.search_pending"),
            (
                "waiting words",
                "SELECT count(*) FROM core.search_pending WHERE doc IS NOT NULL",
            ),
        ] {
            let count = sqlx::query_scalar(sql).fetch_one(tx.conn()).await.unwrap();
            rows.insert(name, count);
        }
        tx.commit().await.unwrap();
        rows
    }
}
