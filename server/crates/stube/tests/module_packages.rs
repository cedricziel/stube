//! Fetching and checking a module's version from a release, against a made-up GitHub.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/github.rs"]
mod github;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use github::{API, COMPONENT, FILES, GitHub, hex, manifest};
use serde_json::{Value, json};
use stube::module_packages::{ATTEMPTS, ApiHandle, Beside, FETCH_JOB, Installer, contribute};
use stube::wasm_modules::AtStart;
use stube_db::module_packages;
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{ErrorCode, JobControl, JobCtx, JobError, JobId, JobKind, JobOutcome};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{
    AccountId, BoxFuture, CORE_ID, Contributions, Manifest, Module, ModuleError, ModulesConfig,
    Registry, Validators, contributions,
};
use uuid::Uuid;

struct Quiet;

impl JobControl for Quiet {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

/// The server is stopping.
struct Stopping;

impl JobControl for Stopping {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::ready(()))
    }

    fn complete_in<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

/// The core, with nothing but the job.
struct Core(ApiHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(CORE_ID, "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contribute(&self.0)(contributions)
    }
}

struct Fixture {
    test: TestDb,
    github: Arc<GitHub>,
    job: JobKind,
    id: Uuid,
}

impl Fixture {
    /// Version 1.0.0 of `ada/shelf` was asked for.
    async fn new() -> Self {
        let test = TestDb::migrated().await.unwrap();
        let github = Arc::new(GitHub::default());
        let handle = ApiHandle::default();
        let beside = Beside {
            modules: Box::new(|| vec![Box::new(stube_tables::Tables::default())]),
            claimed: vec!["broken".to_owned()],
        };
        let installer = Installer {
            outbound: github.clone(),
            beside: Arc::new(beside),
        };
        handle.set(test.db().clone(), Some(installer), AtStart::default());
        let mut registry = Registry::default();
        registry.register_core(Box::new(Core(handle))).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_gateway::register_validators(&mut validators);
        let collected = contributions::collect(&order, &validators).unwrap();
        let (_, job) = collected.contributions.get::<JobKind>().next().unwrap();
        let job = job.clone();
        let id = Uuid::now_v7();
        let mut tx = test.db().instance_tx().await.unwrap();
        let (job_id, account) = (Uuid::now_v7(), AccountId::new());
        module_packages::request(&mut tx, id, "ada/shelf", "1.0.0", job_id, account)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Self {
            test,
            github,
            job,
            id,
        }
    }

    async fn runs(&self, attempt: u32) -> JobOutcome {
        self.runs_under(attempt, Arc::new(Quiet)).await
    }

    async fn runs_under(&self, attempt: u32, control: Arc<dyn JobControl>) -> JobOutcome {
        let ctx = JobCtx::new(JobId::new(), FETCH_JOB, None, attempt, control);
        let payload = json!({"id": self.id}).to_string();
        self.job.handler.run(ctx, payload).await
    }

    /// The row, with its files in PostgreSQL's hexadecimal form.
    async fn row(&self) -> Value {
        let mut tx = self.test.db().instance_tx().await.unwrap();
        sqlx::query_scalar("SELECT to_jsonb(p) FROM core.module_packages p WHERE id = $1")
            .bind(self.id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn fails(&self, code: &str) -> Value {
        assert_eq!(self.runs(1).await, JobOutcome::Done);
        let row = self.row().await;
        assert_eq!(row["failure"], code, "{row}");
        assert_eq!(row["state"], "failed");
        assert!(row["component"].is_null() && row["module_id"].is_null());
        row
    }
}

#[tokio::test]
async fn exact_version_becomes_ready() {
    for tag in ["v1.0.0", "1.0.0"] {
        let f = Fixture::new().await;
        let about = manifest("shelf", "1.0.0");
        f.github.publishes(tag, &about, COMPONENT);
        assert_eq!(f.runs(1).await, JobOutcome::Done);

        let row = f.row().await;
        assert_eq!(row["state"], "ready", "{}", row["failure_detail"]);
        assert_eq!(row["repository_id"], 7);
        assert_eq!(row["module_id"], "shelf");
        assert_eq!(row["component"], format!("\\x{}", hex(COMPONENT)));
        let digest = module_packages::digest(about.as_bytes(), COMPONENT);
        assert_eq!(row["sha256"], format!("\\x{}", hex(&digest)));
        let actions = &row["actions"];
        let effects: BTreeMap<_, _> = actions
            .as_array()
            .unwrap()
            .iter()
            .map(|action| (action["action"].as_str().unwrap(), &action["effect"]))
            .collect();
        assert_eq!(effects["list_items"], "read");
        assert_eq!(effects["add_item"], "write");
        assert_ne!(actions[0]["title"].as_str().unwrap(), "");

        // A second run, after the first could not report its end, changes nothing.
        let asked = f.github.asked().len();
        assert_eq!(f.runs(2).await, JobOutcome::Done);
        assert_eq!(f.row().await["state"], "ready");
        assert_eq!(f.github.asked().len(), asked);
    }
}

#[tokio::test]
async fn what_is_not_there_is_named() {
    let f = Fixture::new().await;
    f.fails("repository-not-found").await;

    let f = Fixture::new().await;
    f.github.says(API, 200, json!({"id": 7}).to_string());
    f.fails("release-not-found").await;

    let f = Fixture::new().await;
    let mut release = f
        .github
        .publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
    release["assets"].as_array_mut().unwrap().pop();
    f.github.release("v1.0.0", &release);
    f.fails("file-missing").await;
}

#[tokio::test]
async fn changeable_release_is_refused() {
    for (field, value) in [("immutable", false), ("draft", true)] {
        let f = Fixture::new().await;
        let mut release = f
            .github
            .publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
        release[field] = json!(value);
        f.github.release("v1.0.0", &release);
        f.fails("release-changeable").await;
    }
}

#[tokio::test]
async fn wrong_digest_keeps_nothing() {
    let f = Fixture::new().await;
    f.github
        .publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
    let mut other = COMPONENT.to_vec();
    *other.last_mut().unwrap() ^= 1;
    f.github
        .says(&format!("{FILES}/v1.0.0/module.wasm"), 200, other);
    f.fails("digest-mismatch").await;

    // GitHub announces less than it sends.
    let f = Fixture::new().await;
    f.github
        .publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
    f.github.says(
        &format!("{FILES}/v1.0.0/module.toml"),
        200,
        vec![b'#'; 70_000],
    );
    f.fails("file-too-large").await;
}

#[tokio::test]
async fn other_version_in_the_manifest_is_refused() {
    let f = Fixture::new().await;
    f.github
        .publishes("v1.0.0", &manifest("shelf", "1.0.1"), COMPONENT);
    f.fails("version-mismatch").await;
}

#[tokio::test]
async fn path_as_an_id_writes_nothing() {
    for id in ["../../shelf", "/tmp/shelf", "core", ""] {
        let f = Fixture::new().await;
        f.github
            .publishes("v1.0.0", &manifest(id, "1.0.0"), COMPONENT);
        f.fails("id-invalid").await;
    }
}

#[tokio::test]
async fn unfit_component_names_what_does_not_fit() {
    let f = Fixture::new().await;
    let about = manifest("shelf", "1.0.0").replace("^1.63", "^99");
    f.github.publishes("v1.0.0", &about, COMPONENT);
    let row = f.fails("cannot-run").await;
    let detail = row["failure_detail"].as_str().unwrap();
    assert!(detail.contains("contract `^99`"), "{detail}");

    // PostgreSQL stores no NUL.
    let f = Fixture::new().await;
    let about = manifest("shelf", "1.0.0").replace("^1.63", "^9\\u0000");
    f.github.publishes("v1.0.0", &about, COMPONENT);
    assert!(f.fails("cannot-run").await["failure_detail"].is_string());

    let f = Fixture::new().await;
    f.github
        .publishes("v1.0.0", &manifest("shelf", "1.0.0"), b"not a component");
    assert!(f.fails("cannot-run").await["failure_detail"].is_string());
}

#[tokio::test]
async fn taken_id_is_refused() {
    for id in ["tables", "broken"] {
        let f = Fixture::new().await;
        f.github
            .publishes("v1.0.0", &manifest(id, "1.0.0"), COMPONENT);
        f.fails("id-taken").await;
    }
}

#[tokio::test]
async fn id_of_another_publisher_is_refused() {
    let f = Fixture::new().await;
    f.github
        .publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
    let db = f.test.db();
    let mut tx = db.instance_tx().await.unwrap();
    let (theirs, account) = (Uuid::now_v7(), AccountId::new());
    module_packages::request(
        &mut tx,
        theirs,
        "bo/shelf",
        "3.0.0",
        Uuid::now_v7(),
        account,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    module_packages::checking(db, theirs).await.unwrap();
    let checked = module_packages::Checked {
        repository_id: 8,
        module_id: "shelf",
        module_name: "Shelf",
        manifest: b"",
        component: b"",
        sha256: [0; 32],
        actions: json!([]),
    };
    module_packages::ready(db, theirs, &checked).await.unwrap();
    let mut tx = db.instance_tx().await.unwrap();
    module_packages::approve(&mut tx, theirs, &"00".repeat(32), account)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    f.fails("other-publisher").await;
}

#[tokio::test]
async fn unreachable_github_fails_after_its_retries() {
    for (status, code) in [(502, "github-unreachable"), (429, "github-busy")] {
        let f = Fixture::new().await;
        f.github.says(API, status, "");
        let mut waited = Duration::ZERO;
        for attempt in 1..ATTEMPTS {
            let JobOutcome::Retry {
                after: Some(after),
                code: reason,
            } = f.runs(attempt).await
            else {
                panic!("attempt {attempt} did not ask for another");
            };
            assert_eq!(reason.as_str(), code);
            waited += after;
            assert_eq!(f.row().await["state"], "fetching");
        }
        // The queue shortens each delay by up to half.
        assert!(waited / 2 > Duration::from_hours(1), "{waited:?}");
        assert_eq!(f.runs(ATTEMPTS).await, JobOutcome::Done);
        assert_eq!(f.row().await["failure"], code);
    }
}

#[tokio::test]
async fn check_that_ended_the_server_is_not_repeated() {
    let f = Fixture::new().await;
    f.github
        .publishes("v1.0.0", &manifest("shelf", "1.0.0"), COMPONENT);
    module_packages::checking(f.test.db(), f.id).await.unwrap();
    f.fails("check-interrupted").await;
    assert_eq!(f.github.asked().len(), 0);
}

#[tokio::test]
async fn stopping_server_does_not_wait_for_github() {
    let f = Fixture::new().await;
    let outcome = f.runs_under(1, Arc::new(Stopping)).await;
    let code = ErrorCode::CANCELLED;
    assert_eq!(outcome, JobOutcome::Retry { after: None, code });
    assert_eq!(f.row().await["state"], "fetching");
}

#[tokio::test]
async fn discarded_version_is_not_fetched() {
    let mut f = Fixture::new().await;
    f.id = Uuid::now_v7();
    assert_eq!(f.runs(1).await, JobOutcome::Done);
    assert_eq!(f.github.asked().len(), 0);
}
