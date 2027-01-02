//! The parity harness (mcp-host task 6.1): one throwaway server with the demo module,
//! drives the same operation over REST and over `/mcp`, and compares what a client sees.

#![expect(
    dead_code,
    reason = "each test binary that includes the harness uses a different part of it"
)]
#![expect(
    unreachable_pub,
    reason = "the harness is included as a private module by two test binaries"
)]
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod answers;

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use serde_json::{Value, json};
use stube::server;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::db::sqlx;
use stube_sdk::mcp::ToolSpec;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::time;
use stube_sdk::{AccountId, GlobalId, HouseholdId, RouteSpec};
use stube_testkit::demo::Demo;
use tempfile::TempDir;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::inprocess::{self, base_env, serve, sources};
use crate::net;

/// The MCP client id the fixture's approval names.
pub const CLIENT: &str = "parity";

/// The search types whose source declares a version above 1 and that a test either writes
/// documents of by hand or counts events around. Add a type here when both hold, so the
/// `core.search-versions` job leaves it alone ([`Fixture::mark_search_sources_current`]). The
/// job runs every five minutes of the clock: it would remove documents no source lists, and
/// its rebuild ends with an event that a test which expects none finds by chance.
///
/// Sorted, as the server's `core.search-versions` job writes the same rows at the same time
/// in this order: another order can deadlock with it.
const SEARCH_KINDS: [&str; 8] = [
    "calendar/event",
    "contacts/card",
    "files/file",
    "files/folder",
    "photos/asset",
    "tasks/chore",
    "tasks/item",
    "tasks/list",
];

/// A running server with one household, one account and the demo module.
pub struct Fixture {
    db: TestDb,
    dir: TempDir,
    /// The server's address.
    pub addr: String,
    running: Option<inprocess::Running>,
    /// The account's household.
    pub home: HouseholdId,
    /// A second household the account can join, for resolve and listing tests.
    pub other: HouseholdId,
    /// The account.
    pub account: AccountId,
    key: stube_identity::tokens::keys::ActiveKey,
}

impl Fixture {
    /// The server's data directory, where its master key and `update.json` lie.
    #[must_use]
    pub fn data_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("data")
    }

    /// The environment of another process on this server's database.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        base_env(&self.db, &self.addr)
    }

    /// A migrated database and a started server with MCP on.
    pub async fn new() -> Self {
        Self::with_modules(vec![Box::new(Demo::new())]).await
    }

    /// A fixture with caller-supplied modules, for parity tests of core services.
    pub async fn with_modules(modules: Vec<Box<dyn stube_sdk::Module>>) -> Self {
        Self::with_modules_and_env(modules, &[]).await
    }

    /// A fixture with caller-supplied modules and extra server environment values.
    pub async fn with_modules_and_env(
        modules: Vec<Box<dyn stube_sdk::Module>>,
        extra_env: &[(&str, &str)],
    ) -> Self {
        Self::with_modules_env_and_egress(modules, extra_env, None).await
    }

    /// [`Self::with_modules_and_env`] with the guarded outbound client that the server hands
    /// to its modules.
    pub async fn with_modules_env_and_egress(
        modules: Vec<Box<dyn stube_sdk::Module>>,
        extra_env: &[(&str, &str)],
        egress: Option<Arc<dyn stube_sdk::HttpOutbound>>,
    ) -> Self {
        Self::with_loaded(modules, extra_env, |loaded| match egress {
            Some(egress) => loaded.with_egress(egress),
            None => loaded,
        })
        .await
    }

    /// [`Self::with_modules_and_env`] with a server that `change` prepares further.
    pub async fn with_loaded(
        modules: Vec<Box<dyn stube_sdk::Module>>,
        extra_env: &[(&str, &str)],
        change: impl FnOnce(server::Loaded) -> server::Loaded,
    ) -> Self {
        let db = TestDb::new().await.unwrap();
        let dir = TempDir::new().unwrap();
        let addr = format!("127.0.0.1:{}", net::closed_port());
        let mut env = base_env(&db, &addr);
        env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
        env.push(("STUBE_MCP__ENABLED", "true".to_owned()));
        env.extend(
            extra_env
                .iter()
                .map(|(key, value)| (*key, (*value).to_owned())),
        );
        let loaded = server::load(&sources(&env, &dir), modules).unwrap();
        let running = serve(change(loaded), Router::new());
        running.wait_ready(&addr).await;

        let home = Households::new(db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let other = Households::new(db.db().clone())
            .create("Other")
            .await
            .unwrap()
            .id;
        let account = AccountId::new();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', 'parity', 'Parity', now())",
        )
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let key = signing_key(&db, &dir).await;
        let fixture = Self {
            db,
            dir,
            addr,
            running: Some(running),
            home,
            other,
            account,
            key,
        };
        fixture.approve().await;
        fixture.mark_search_sources_current().await;
        fixture
    }

    /// Records every document version a search source declares as already reached in both
    /// households. Tests write rows by hand (and the scheduler runs); without this the
    /// `core.search-versions` job would rebuild those kinds from their source, as it does
    /// after an upgrade, the sweep would delete rows no source lists, and the end of the
    /// rebuild would be an event of its own.
    async fn mark_search_sources_current(&self) {
        for household in [self.home, self.other] {
            let mut tx = ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(household, "search.test"))
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO core.search_source_versions (household_id, kind, version) \
                 SELECT $1, kind, 1000000 FROM unnest($2::text[]) AS kind \
                 ON CONFLICT DO NOTHING",
            )
            .bind(household)
            .bind(SEARCH_KINDS.as_slice())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    }

    /// Inserts one searchable note and grants the fixture account `view` on it.
    pub async fn seed_search_note(&self, title: &str, body: &str) -> GlobalId {
        let id = Uuid::now_v7();
        let global_id = GlobalId::from_parts("notes", "note", id).unwrap();
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "search.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.search_documents \
               (household_id, object_id, kind, revision, title, body, lang, facets, \
                created_at, updated_at, generation, tsv, fold) \
             VALUES ($1, $2, 'notes/note', 1, $3, $4, 'simple', '{}'::jsonb, now(), now(), 1, \
               core.search_tsv3('simple', $3, $4), $5)",
        )
        .bind(self.home)
        .bind(id)
        .bind(title)
        .bind(body)
        .bind(stube_search::INDEX_FOLD)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.authz_tuples \
               (id, household_id, object_type, object_id, relation, subject_type, \
                subject_id, created_at) \
             VALUES ($1, $2, 'notes/note', $3, 'viewer', 'core/account', $4, now())",
        )
        .bind(Uuid::now_v7())
        .bind(self.home)
        .bind(id)
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        global_id
    }

    /// One unread notification of `kind`, as `Notify::send` stores it.
    pub async fn seed_notification(
        &self,
        recipient: AccountId,
        kind: &str,
        subject: Option<&GlobalId>,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "notify.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.notifications \
               (household_id, id, account_id, kind, category, title, body, subject) \
             VALUES ($1, $2, $3, $4, 'news', 'Something happened', '', $5)",
        )
        .bind(self.home)
        .bind(id)
        .bind(recipient)
        .bind(kind)
        .bind(subject.map(ToString::to_string))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// Grants the fixture account `view` on `note` again.
    pub async fn share_note(&self, note: &GlobalId) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "notify.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.authz_tuples \
               (id, household_id, object_type, object_id, relation, subject_type, \
                subject_id, created_at) \
             VALUES ($1, $2, 'notes/note', $3, 'viewer', 'core/account', $4, now())",
        )
        .bind(Uuid::now_v7())
        .bind(self.home)
        .bind(note.uuid())
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// A first-party token for the fixture account that names no household.
    pub fn instance_token(&self, scopes: &str) -> String {
        use stube_identity::tokens::jwt;

        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let claims = serde_json::json!({
            "iss": format!("http://{}", self.addr), "sub": self.account.to_string(),
            "aud": format!("http://{}/api", self.addr), "exp": now + 600, "iat": now,
            "jti": Uuid::now_v7(), "client_id": CLIENT, "scope": scopes,
            "kind": "user", "sid": Uuid::now_v7(), "auth_time": now,
        });
        jwt::sign(&self.key, jwt::ACCESS_TYP, &claims).unwrap()
    }

    /// Takes every grant on `note` away.
    pub async fn unshare_note(&self, note: &GlobalId) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "notify.test"))
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM core.authz_tuples WHERE object_type = 'notes/note' AND object_id = $1",
        )
        .bind(note.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Inserts one activity for an object visible to the fixture account.
    pub async fn seed_activity(
        &self,
        kind: &str,
        object: &GlobalId,
        published: stube_sdk::time::OffsetDateTime,
    ) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "activity.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.activities \
               (household_id, id, type, actor_kind, actor_id, object_kind, object_id, \
                origin_kind, origin_id, published) \
             VALUES ($1, $2, $3, 'core/account', $4, $5, $6, \
                     CASE WHEN $3 = 'Delete' THEN $5 END, \
                     CASE WHEN $3 = 'Delete' THEN $6 END, $7)",
        )
        .bind(self.home)
        .bind(Uuid::now_v7())
        .bind(kind)
        .bind(self.account)
        .bind(format!("{}/{}", object.module(), object.type_name()))
        .bind(object.uuid())
        .bind(published)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// A `Create` of `object` that `actor` did.
    pub async fn seed_activity_by(
        &self,
        actor: AccountId,
        object: &GlobalId,
        published: stube_sdk::time::OffsetDateTime,
    ) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "activity.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.activities \
               (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
             VALUES ($1, $2, 'Create', 'core/account', $3, $4, $5, $6)",
        )
        .bind(self.home)
        .bind(Uuid::now_v7())
        .bind(actor)
        .bind(format!("{}/{}", object.module(), object.type_name()))
        .bind(object.uuid())
        .bind(published)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Removes `account` from the home household.
    pub async fn leave_home(&self, account: AccountId) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(self.home)
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// An account that is a member of the other household only.
    pub async fn stranger(&self) -> AccountId {
        let account = self.new_member().await;
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.memberships SET household_id = $1 WHERE account_id = $2")
            .bind(self.other)
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        account
    }

    /// Inserts a Delete whose shared origin is visible to the fixture account.
    pub async fn seed_delete_activity_from(
        &self,
        object: &GlobalId,
        origin: &GlobalId,
        published: stube_sdk::time::OffsetDateTime,
    ) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "activity.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.activities \
               (household_id, id, type, actor_kind, actor_id, object_kind, object_id, \
                origin_kind, origin_id, published) \
             VALUES ($1, $2, 'Delete', 'core/account', $3, $4, $5, $6, $7, $8)",
        )
        .bind(self.home)
        .bind(Uuid::now_v7())
        .bind(self.account)
        .bind(format!("{}/{}", object.module(), object.type_name()))
        .bind(object.uuid())
        .bind(format!("{}/{}", origin.module(), origin.type_name()))
        .bind(origin.uuid())
        .bind(published)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Inserts hidden Photos activity candidates with stable IDs for cursor tests.
    pub async fn seed_hidden_photo_activities(&self, count: i64) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "activity.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.activities \
               (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
             SELECT $1, \
                    ('00000000-0000-7000-8000-' || lpad(sequence::text, 12, '0'))::uuid, \
                    'Create', 'core/account', $2, 'photos/photo', $3, \
                    transaction_timestamp() - sequence * interval '1 second' \
             FROM generate_series(1, $4::bigint) AS generated(sequence)",
        )
        .bind(tx.household())
        .bind(self.account)
        .bind(Uuid::now_v7())
        .bind(count)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Inserts `count` hidden Photos activities one millisecond apart, older than `newest`.
    pub async fn seed_dense_hidden_photo_activities(
        &self,
        newest: stube_sdk::time::OffsetDateTime,
        count: i64,
    ) {
        let mut tx = ModuleTxSource::core(self.db.db().clone())
            .begin(&TxScope::for_job(self.home, "activity.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.activities \
               (household_id, id, type, actor_kind, actor_id, object_kind, object_id, published) \
             SELECT $1, \
                    ('00000000-0000-7000-8000-' || lpad(sequence::text, 12, '0'))::uuid, \
                    'Create', 'core/account', $2, 'photos/photo', $3, \
                    $4::timestamptz - sequence * interval '1 millisecond' \
             FROM generate_series(1, $5::bigint) AS generated(sequence)",
        )
        .bind(tx.household())
        .bind(self.account)
        .bind(Uuid::now_v7())
        .bind(newest)
        .bind(count)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Creates a second household member and returns a user token for it.
    pub async fn other_member_token(&self, scopes: &str, audience: &str) -> String {
        let account = self.new_member().await;
        self.token_for(account, "user", scopes, audience)
    }

    /// A token of `kind` for `account`, which may be a member from [`Self::new_member`].
    pub fn token_for(
        &self,
        account: AccountId,
        kind: &str,
        scopes: &str,
        audience: &str,
    ) -> String {
        token(
            &self.key, &self.addr, account, self.home, scopes, kind, audience,
        )
    }

    /// A token of `kind` that the OAuth client `client` holds for `account`.
    pub fn client_token(
        &self,
        client: &str,
        account: AccountId,
        kind: &str,
        scopes: &str,
        audience: &str,
    ) -> String {
        self.session_token(client, account, kind, scopes, audience)
            .0
    }

    /// The signed token and its refresh family id, for tests that exercise session provenance.
    pub fn session_token(
        &self,
        client: &str,
        account: AccountId,
        kind: &str,
        scopes: &str,
        audience: &str,
    ) -> (String, Uuid) {
        use stube_identity::tokens::jwt;

        let sid = Uuid::now_v7();

        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let claims = serde_json::json!({
            "iss": format!("http://{}", self.addr), "sub": account.to_string(),
            "aud": format!("http://{}{audience}", self.addr), "exp": now + 600, "iat": now,
            "jti": Uuid::now_v7(), "client_id": client, "scope": scopes,
            "kind": kind, "sid": sid, "auth_time": now,
            "hh": self.home.to_string(),
        });
        (jwt::sign(&self.key, jwt::ACCESS_TYP, &claims).unwrap(), sid)
    }

    /// The database as its administrator sees it, past row level security.
    pub async fn admin_pool(&self) -> sqlx::PgPool {
        sqlx::PgPool::connect(self.db.admin_url()).await.unwrap()
    }

    /// Runs `statements` as the database's administrator, past row level security.
    pub async fn admin_sql(&self, statements: &[&'static str]) {
        let admin = self.admin_pool().await;
        for statement in statements {
            sqlx::query(*statement).execute(&admin).await.unwrap();
        }
    }

    /// Makes storing any answer under an `Idempotency-Key` fail.
    pub async fn refuse_replay_records(&self) {
        let admin = sqlx::PgPool::connect(self.db.admin_url()).await.unwrap();
        for statement in [
            "CREATE FUNCTION core.refuse_replay() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN RAISE EXCEPTION 'no replay records'; END $$",
            "CREATE TRIGGER refuse_replay BEFORE UPDATE ON core.idempotency_keys \
             FOR EACH ROW WHEN (NEW.state = 'completed') \
             EXECUTE FUNCTION core.refuse_replay()",
        ] {
            sqlx::query(statement).execute(&admin).await.unwrap();
        }
    }

    /// Makes the account an owner of `household`.
    pub async fn own(&self, household: HouseholdId) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(
            "UPDATE core.memberships SET role = 'owner' \
             WHERE household_id = $1 AND account_id = $2",
        )
        .bind(household)
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Makes the account an owner of its household.
    pub async fn own_home(&self) {
        self.own(self.home).await;
    }

    /// An `instance:admin` token of the web client for the account, which signed in `age`
    /// ago. It names no household; the account needs the flag as well.
    pub fn instance_admin_token(&self, age: Duration) -> String {
        use stube_identity::tokens::jwt;

        let now = time::OffsetDateTime::now_utc();
        let claims = serde_json::json!({
            "iss": format!("http://{}", self.addr), "sub": self.account.to_string(),
            "aud": format!("http://{}/api", self.addr), "exp": now.unix_timestamp() + 600,
            "iat": now.unix_timestamp(), "jti": Uuid::now_v7(), "client_id": "stube-web",
            "scope": "openid instance:admin", "kind": "user", "sid": Uuid::now_v7(),
            "auth_time": (now - age).unix_timestamp(),
        });
        jwt::sign(&self.key, jwt::ACCESS_TYP, &claims).unwrap()
    }

    /// Adds a member to the household. Approve it with [`Self::approve_account`] before
    /// it calls `/mcp`.
    pub async fn new_member(&self) -> AccountId {
        let account = AccountId::new();
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, 'Other', now())",
        )
        .bind(account)
        .bind(format!("parity-{}", Uuid::now_v7()))
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(self.home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        account
    }

    /// Creates an approved agent account for MCP authorization tests.
    pub async fn other_member_agent_token(&self, scopes: &str, audience: &str) -> String {
        let account = AccountId::new();
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, 'Other agent', now())",
        )
        .bind(account)
        .bind(format!("parity-agent-{}", Uuid::now_v7()))
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(self.home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        self.approve_account(account).await;
        token(
            &self.key, &self.addr, account, self.home, scopes, "agent", audience,
        )
    }

    /// Stops the server and starts one with `modules` on the same data.
    pub async fn restart_with(&mut self, modules: Vec<Box<dyn stube_sdk::Module>>) {
        let loaded = server::load(&self.sources(&[]), modules).unwrap();
        self.restart(loaded).await;
    }

    /// The configuration of this server, with `more`.
    pub fn sources(&self, more: &[(&'static str, String)]) -> stube::config::Sources {
        let mut env = self.env();
        env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{}", self.addr)));
        env.push(("STUBE_MCP__ENABLED", "true".to_owned()));
        env.extend_from_slice(more);
        sources(&env, &self.dir)
    }

    /// Stops the server and starts `loaded` in its place.
    pub async fn restart(&mut self, loaded: server::Loaded) {
        if let Some(running) = self.running.take() {
            running.shutdown().await.unwrap();
        }
        let running = serve(loaded, Router::new());
        running.wait_ready(&self.addr).await;
        self.running = Some(running);
    }

    /// Stops the server.
    pub async fn stop(mut self) {
        if let Some(running) = self.running.take() {
            running.shutdown().await.unwrap();
        }
    }

    /// The database's administrator URL, which bypasses row-level security.
    #[must_use]
    pub fn admin_url(&self) -> &str {
        self.db.admin_url()
    }

    /// The database.
    #[must_use]
    pub fn db(&self) -> &Db {
        self.db.db()
    }

    /// The directory holding the server's data.
    #[must_use]
    pub fn dir(&self) -> &TempDir {
        &self.dir
    }

    /// Records the approval every MCP call in these tests runs under. It allows unattended
    /// writes: REST has no question to compare a confirmation with.
    async fn approve(&self) {
        self.approve_account(self.account).await;
    }

    pub async fn approve_account(&self, account: AccountId) {
        self.approve_client(account, CLIENT).await;
    }

    pub async fn approve_client(&self, account: AccountId, client: &str) {
        self.approve_client_in(account, client, self.home).await;
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one line for each tool that a test may call"
    )]
    pub async fn approve_client_in(
        &self,
        account: AccountId,
        client: &str,
        household: HouseholdId,
    ) {
        let source = ModuleTxSource::core(self.db.db().clone());
        let mut tx = source
            .begin(&TxScope::for_job(household, "parity"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.mcp_approvals \
               (id, household_id, account_id, client_id, scopes, tool_snapshot, \
                unattended_writes) \
             VALUES ($1, $2, $3, $4, $5, $6, true)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(account)
        .bind(client)
        .bind(vec![
            "core:read".to_owned(),
            "core:write".to_owned(),
            "core:admin".to_owned(),
            "demo:read".to_owned(),
            "demo:write".to_owned(),
            "notes:read".to_owned(),
            "notes:write".to_owned(),
            "calendar:read".to_owned(),
            "calendar:write".to_owned(),
            "files:read".to_owned(),
            "files:write".to_owned(),
            "tasks:read".to_owned(),
            "tables:read".to_owned(),
            "tables:write".to_owned(),
            "contacts:read".to_owned(),
            "contacts:write".to_owned(),
            "tasks:write".to_owned(),
            "music:read".to_owned(),
            "photos:read".to_owned(),
            "photos:write".to_owned(),
            "workflows:read".to_owned(),
            "workflows:write".to_owned(),
        ])
        .bind(
            tool_names()
                .into_iter()
                .chain([
                    "files_list".to_owned(),
                    "calendar_list_calendars".to_owned(),
                    "calendar_create_calendar".to_owned(),
                    "calendar_update_calendar".to_owned(),
                    "calendar_delete_calendar".to_owned(),
                    "calendar_restore_calendar".to_owned(),
                    "calendar_take_over_calendar".to_owned(),
                    "calendar_set_display".to_owned(),
                    "calendar_refresh_calendar".to_owned(),
                    "calendar_create_event".to_owned(),
                    "calendar_update_event".to_owned(),
                    "calendar_list_events".to_owned(),
                    "calendar_list_occurrences".to_owned(),
                    "calendar_get_event".to_owned(),
                    "calendar_put_event".to_owned(),
                    "calendar_delete_event".to_owned(),
                    "calendar_move_event".to_owned(),
                    "calendar_import_events".to_owned(),
                    "calendar_list_deletions".to_owned(),
                    "calendar_restore_event".to_owned(),
                    "files_read".to_owned(),
                    "files_read_text".to_owned(),
                    "tasks_list_shopping".to_owned(),
                    "tables_list".to_owned(),
                    "tables_create".to_owned(),
                    "tables_get".to_owned(),
                    "tables_rename".to_owned(),
                    "tables_add_field".to_owned(),
                    "tables_rename_field".to_owned(),
                    "tables_list_apps".to_owned(),
                    "tables_get_app".to_owned(),
                    "tables_publish_app".to_owned(),
                    "tables_unpublish_app".to_owned(),
                    "tables_add_row".to_owned(),
                    "tables_get_row".to_owned(),
                    "tables_edit_row".to_owned(),
                    "tables_delete_row".to_owned(),
                    "tables_list_rows".to_owned(),
                    "tables_list_members".to_owned(),
                    "tables_share".to_owned(),
                    "tables_revoke".to_owned(),
                    "tables_read".to_owned(),
                    "tasks_list_lists".to_owned(),
                    "tasks_create_list".to_owned(),
                    "tasks_rename_list".to_owned(),
                    "contacts_list_books".to_owned(),
                    "contacts_create_book".to_owned(),
                    "contacts_rename_book".to_owned(),
                    "contacts_delete_book".to_owned(),
                    "contacts_restore_book".to_owned(),
                    "contacts_take_over_book".to_owned(),
                    "contacts_list_cards".to_owned(),
                    "contacts_get_card".to_owned(),
                    "contacts_create_card".to_owned(),
                    "contacts_update_phone".to_owned(),
                    "contacts_update_card".to_owned(),
                    "contacts_delete_card".to_owned(),
                    "contacts_move_card".to_owned(),
                    "contacts_import_cards".to_owned(),
                    "contacts_list_deletions".to_owned(),
                    "contacts_restore_card".to_owned(),
                    "tasks_list_chores".to_owned(),
                    "tasks_list_due_chores".to_owned(),
                    "tasks_add_chore".to_owned(),
                    "tasks_complete_chore".to_owned(),
                    "tasks_add_item".to_owned(),
                    "tasks_add_items".to_owned(),
                    "tasks_set_checked".to_owned(),
                    "tasks_rename_item".to_owned(),
                    "tasks_edit_chore".to_owned(),
                    "tasks_delete_item".to_owned(),
                    "tasks_delete_chore".to_owned(),
                    "tasks_clear_completed".to_owned(),
                    "tasks_undo_delete".to_owned(),
                    "tasks_delete_list".to_owned(),
                    "tasks_restore_list".to_owned(),
                    "tasks_take_over_list".to_owned(),
                    "tasks_list_deletions".to_owned(),
                    "tasks_move_item".to_owned(),
                    "tasks_move_chore".to_owned(),
                    "files_create_folder".to_owned(),
                    "files_write".to_owned(),
                    "files_replace".to_owned(),
                    "files_versions".to_owned(),
                    "files_version_text".to_owned(),
                    "files_sync_report".to_owned(),
                    "files_sync_pairings".to_owned(),
                    "files_stop_sync_pairing".to_owned(),
                    "files_mounts".to_owned(),
                    "files_mount_attach".to_owned(),
                    "files_mount_reading".to_owned(),
                    "files_mount_scan".to_owned(),
                    "files_mount_detach".to_owned(),
                    "files_restore_version".to_owned(),
                    "files_list_notebooks".to_owned(),
                    "files_create_notebook".to_owned(),
                    "files_remove_notebook".to_owned(),
                    "files_list_notes".to_owned(),
                    "files_get_paperwork".to_owned(),
                    "files_set_paperwork".to_owned(),
                    "files_remove_paperwork".to_owned(),
                    "files_note_links".to_owned(),
                    "files_rename_note".to_owned(),
                    "files_move_note".to_owned(),
                    "files_list_note_tags".to_owned(),
                    "files_list_trash".to_owned(),
                    "files_restore".to_owned(),
                    "music_list_tracks".to_owned(),
                    "music_get_track".to_owned(),
                    "music_list_albums".to_owned(),
                    "music_get_album".to_owned(),
                    "music_list_artists".to_owned(),
                    "music_get_artist".to_owned(),
                    "photos_create_album".to_owned(),
                    "photos_get_album".to_owned(),
                    "photos_update_album".to_owned(),
                    "photos_list_albums".to_owned(),
                    "photos_list_album_assets".to_owned(),
                    "photos_add_to_album".to_owned(),
                    "photos_remove_from_album".to_owned(),
                    "photos_get_asset".to_owned(),
                    "photos_lookup".to_owned(),
                    "photos_map_clusters".to_owned(),
                    "photos_status".to_owned(),
                    "photos_list_persons".to_owned(),
                    "photos_get_person".to_owned(),
                    "photos_list_person_faces".to_owned(),
                    "photos_list_asset_faces".to_owned(),
                    "photos_update_person".to_owned(),
                    "photos_merge_persons".to_owned(),
                    "photos_split_person".to_owned(),
                    "photos_assign_face".to_owned(),
                    "photos_take_off_person".to_owned(),
                    "photos_delete_person".to_owned(),
                    "photos_suggest_album".to_owned(),
                    "photos_get_album_suggestion".to_owned(),
                    "photos_list_phone_backups".to_owned(),
                    "photos_set_state".to_owned(),
                    "workflows_list".to_owned(),
                    "workflows_create".to_owned(),
                    "workflows_get".to_owned(),
                    "workflows_update".to_owned(),
                    "workflows_disable".to_owned(),
                    "workflows_delete".to_owned(),
                    "workflows_enable".to_owned(),
                    "workflows_list_runs".to_owned(),
                    "workflows_get_run".to_owned(),
                    "workflows_retry_run".to_owned(),
                ])
                .collect::<Vec<_>>(),
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Extends every approval so far to an outside module and these tools of it.
    pub async fn approve_module(&self, module: &str, tools: &[&str]) {
        let names: Vec<_> = tools
            .iter()
            .map(|tool| format!("{module}_{tool}"))
            .collect();
        sqlx::query(
            "UPDATE core.mcp_approvals SET scopes = scopes || $1, \
               tool_snapshot = tool_snapshot || $2",
        )
        .bind(vec![format!("{module}:read"), format!("{module}:write")])
        .bind(names)
        .execute(&self.admin_pool().await)
        .await
        .unwrap();
    }

    /// Adds the account to the other household.
    pub async fn join_other(&self) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(self.other)
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Removes the account from the other household.
    pub async fn leave_other(&self) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(self.other)
            .bind(self.account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A token for the fixture account.
    pub fn token(
        &self,
        kind: &str,
        scopes: &str,
        audience: &str,
        household: HouseholdId,
    ) -> String {
        token(
            &self.key,
            &self.addr,
            self.account,
            household,
            scopes,
            kind,
            audience,
        )
    }

    /// A token of the fixture account's web session at a server whose public URL is `origin`.
    pub fn web_token(&self, origin: &str, scopes: &str) -> String {
        use stube_identity::tokens::jwt;

        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let claims = serde_json::json!({
            "iss": origin, "sub": self.account.to_string(), "aud": format!("{origin}/api"),
            "exp": now + 600, "iat": now, "jti": Uuid::now_v7(), "client_id": "stube-web",
            "scope": scopes, "kind": "user", "sid": Uuid::now_v7(), "auth_time": now,
            "hh": self.home.to_string(),
        });
        jwt::sign(&self.key, jwt::ACCESS_TYP, &claims).unwrap()
    }

    /// A web session of `account` in `household`, at this server.
    pub fn web_token_in(&self, household: HouseholdId, account: AccountId, scopes: &str) -> String {
        use stube_identity::tokens::jwt;

        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let claims = serde_json::json!({
            "iss": format!("http://{}", self.addr), "sub": account.to_string(),
            "aud": format!("http://{}/api", self.addr), "exp": now + 600, "iat": now,
            "jti": Uuid::now_v7(), "client_id": "stube-web", "scope": scopes,
            "kind": "user", "sid": Uuid::now_v7(), "auth_time": now,
            "hh": household.to_string(),
        });
        jwt::sign(&self.key, jwt::ACCESS_TYP, &claims).unwrap()
    }

    /// A signed access token for a persisted share-link fixture.
    pub fn link_token(&self, id: &GlobalId) -> String {
        self.link_token_with_scope(id, "notes:read")
    }

    /// A signed access token for a persisted share-link fixture, carrying `scope`.
    pub fn link_token_with_scope(&self, id: &GlobalId, scope: &str) -> String {
        use stube_identity::tokens::jwt;

        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let claims = serde_json::json!({
            "iss": format!("http://{}", self.addr),
            "sub": id.to_string(),
            "aud": format!("http://{}/api", self.addr),
            "exp": now + 600,
            "iat": now,
            "jti": Uuid::now_v7(),
            "client_id": "share-link",
            "scope": scope,
            "kind": "link",
            "sid": Uuid::now_v7(),
            "hh": self.home.to_string(),
        });
        jwt::sign(&self.key, jwt::ACCESS_TYP, &claims).unwrap()
    }

    /// A REST call with `token`.
    pub fn rest(&self, token: &str, method: &str, path: &str, body: Option<Value>) -> Reply {
        self.rest_within(PATIENCE, token, method, path, body)
    }

    /// [`Self::rest`] for a request that takes a debug build longer than [`PATIENCE`].
    pub fn rest_within(
        &self,
        patience: Duration,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Reply {
        let body = body.map(|body| body.to_string());
        let mut headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ];
        if let Some(length) = body.as_ref().map(String::len) {
            headers.push(("Content-Length".to_owned(), length.to_string()));
        }
        let body = body.unwrap_or_default();
        request_within(
            patience,
            &self.addr,
            method,
            path,
            &headers,
            body.as_bytes(),
        )
    }

    /// [`Self::rest`] for a client that asks for the languages `accept`.
    pub fn rest_in(&self, token: &str, path: &str, accept: &str) -> Reply {
        let headers = [
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Accept-Language".to_owned(), accept.to_owned()),
        ];
        request(&self.addr, "GET", path, &headers, None)
    }

    /// A REST call without credentials, as a share-link redemption makes.
    pub fn rest_anonymous(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let body = body.map(|body| body.to_string());
        let mut headers = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        if let Some(length) = body.as_ref().map(String::len) {
            headers.push(("Content-Length".to_owned(), length.to_string()));
        }
        request(&self.addr, method, path, &headers, body.as_deref())
    }

    /// A form post without credentials in a header, as a guest's page submits a download.
    pub fn form(&self, path: &str, body: &str, extra: &[(&str, &str)]) -> Reply {
        let mut headers = vec![
            (
                "Content-Type".to_owned(),
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        headers.extend(
            extra
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        );
        request(&self.addr, "POST", path, &headers, Some(body))
    }

    /// A REST call with caller-supplied headers and an optional raw body.
    pub fn rest_with_headers(
        &self,
        token: &str,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&str>,
    ) -> Reply {
        let mut headers: Vec<_> = headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();
        headers.push(("Authorization".to_owned(), format!("Bearer {token}")));
        if let Some(body) = body {
            headers.push(("Content-Length".to_owned(), body.len().to_string()));
        }
        request(&self.addr, method, path, &headers, body)
    }

    /// A REST call with an additional idempotency key.
    pub fn rest_with_idempotency(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
        key: &str,
    ) -> Reply {
        let body = body.map(|body| body.to_string());
        let mut headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
            ("Idempotency-Key".to_owned(), format!("\"{key}\"")),
        ];
        if let Some(length) = body.as_ref().map(String::len) {
            headers.push(("Content-Length".to_owned(), length.to_string()));
        }
        request(&self.addr, method, path, &headers, body.as_deref())
    }

    /// A `tools/call` over `/mcp` with `token`.
    pub fn mcp_call(&self, token: &str, tool: &str, arguments: &Value) -> Reply {
        self.mcp_call_as(token, tool, arguments, &json!({}))
    }

    /// [`Self::mcp_call`] from an app with `capabilities`.
    pub fn mcp_call_as(
        &self,
        token: &str,
        tool: &str,
        arguments: &Value,
        capabilities: &Value,
    ) -> Reply {
        self.mcp_call_params(token, tool, json!({"arguments":arguments}), capabilities)
    }

    /// Calls a tool and gives `answer` when it asks a question.
    pub fn mcp_answered(&self, token: &str, tool: &str, args: &Value, answer: &Value) -> Reply {
        let able = json!({"elicitation": {}});
        let asked = self.mcp_call_as(token, tool, args, &able);
        let state = &asked.body["result"]["requestState"];
        if state.is_null() {
            return asked;
        }
        let params = json!({"arguments": args, "requestState": state,
                            "inputResponses": {"confirm": answer}});
        self.mcp_call_params(token, tool, params, &able)
    }

    /// [`Self::mcp_answered`] by a person who agrees.
    pub fn mcp_agreed(&self, token: &str, tool: &str, args: &Value) -> Reply {
        let yes = json!({"action": "accept", "content": {"confirm": true}});
        self.mcp_answered(token, tool, args, &yes)
    }

    /// Send call parameters including a response to a server confirmation.
    pub fn mcp_call_params(
        &self,
        token: &str,
        tool: &str,
        mut params: Value,
        capabilities: &Value,
    ) -> Reply {
        params["name"] = json!(tool);
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": capabilities,
        });
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": params,
        })
        .to_string();
        let headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
            (
                "Accept".to_owned(),
                "application/json, text/event-stream".to_owned(),
            ),
            ("MCP-Protocol-Version".to_owned(), "2026-07-28".to_owned()),
            ("Mcp-Method".to_owned(), "tools/call".to_owned()),
            ("Mcp-Name".to_owned(), tool.to_owned()),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        let reply = request(&self.addr, "POST", "/mcp", &headers, Some(&body));
        let result = &reply.body["result"];
        if result["isError"] != true
            && let Some(answer) = result.get("structuredContent")
        {
            answers::assert_declared(tool, answer);
        }
        reply
    }

    /// Lists the tools visible to this MCP client with `token`.
    pub fn mcp_list(&self, token: &str) -> Reply {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                },
            },
        })
        .to_string();
        let headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
            (
                "Accept".to_owned(),
                "application/json, text/event-stream".to_owned(),
            ),
            ("MCP-Protocol-Version".to_owned(), "2026-07-28".to_owned()),
            ("Mcp-Method".to_owned(), "tools/list".to_owned()),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        request(&self.addr, "POST", "/mcp", &headers, Some(&body))
    }
}

/// A module `notes` with one setting for the household and one for each account.
pub struct Preferences;

impl stube_sdk::Module for Preferences {
    fn manifest(&self) -> stube_sdk::Manifest {
        stube_sdk::Manifest::new("notes", "0.1.0")
            .contract("^1")
            .default_enabled(true)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        let one = |key: &str, schema: Value| json!({"type": "object", "properties": {key: schema}, "additionalProperties": false});
        contributions.add(stube_sdk::SettingsSchema::new(
            one("reminders", json!({"type": "boolean", "default": false})),
            one("view", json!({"enum": ["day", "week"], "default": "day"})),
        ));
        Ok(())
    }
}

/// A search-capable fixture module with one resolvable `notes/note` type.
pub struct SearchNotes;

impl stube_sdk::Module for SearchNotes {
    fn manifest(&self) -> stube_sdk::Manifest {
        stube_sdk::Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[stube_sdk::Capability::Authz, stube_sdk::Capability::Search])
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_search_notes(contributions, Arc::new(EmptyNotes));
        Ok(())
    }
}

/// A test-only source whose first page stays active until the test releases it.
pub struct SearchNotesWithGate {
    gate: Arc<ReindexGate>,
}

impl SearchNotesWithGate {
    /// A gated `SearchSource` module and its synchronization gate.
    #[must_use]
    pub fn new() -> (Self, Arc<ReindexGate>) {
        let gate = Arc::new(ReindexGate::default());
        (
            Self {
                gate: Arc::clone(&gate),
            },
            gate,
        )
    }
}

impl stube_sdk::Module for SearchNotesWithGate {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_search_notes(
            contributions,
            Arc::new(BlockingNotes {
                gate: Arc::clone(&self.gate),
            }),
        );
        Ok(())
    }
}

/// Coordinates a test with a reindex worker blocked inside its source.
#[derive(Default)]
pub struct ReindexGate {
    started: Notify,
    release: Notify,
}

impl ReindexGate {
    /// Waits until the worker reaches the blocked source page.
    pub async fn wait_until_running(&self) {
        self.started.notified().await;
    }

    /// Lets the blocked source page finish.
    pub fn release(&self) {
        self.release.notify_one();
    }
}

fn contribute_search_notes(
    contributions: &mut stube_sdk::Contributions,
    source: Arc<dyn stube_sdk::search::DocumentSource>,
) {
    contribute_notes_with_resolver(contributions, source, note_type(false));
}

/// The fixture `note` type; `shareable` gives it a `viewer` share role, so share rows of
/// the type are eligible for the share listings.
fn note_type(shareable: bool) -> stube_sdk::authz::AuthzTypeDef {
    use stube_sdk::authz::{AuthzTypeDef, SubjectType};

    if shareable {
        AuthzTypeDef::new("note")
            .relation("viewer", SubjectType::SHAREES)
            .permission("view", ["viewer"])
            .permission("share", ["household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
    } else {
        AuthzTypeDef::new("note")
            .relation("viewer", [SubjectType::ACCOUNT])
            .permission("view", ["viewer"])
            .visibility("view")
    }
}

fn contribute_notes_with_resolver(
    contributions: &mut stube_sdk::Contributions,
    source: Arc<dyn stube_sdk::search::DocumentSource>,
    note: stube_sdk::authz::AuthzTypeDef,
) {
    use stube_sdk::search::SearchSource;

    contributions.add(note);
    contributions.add(SearchSource::new("notes/note", source));
    let resolver: Box<dyn stube_sdk::ObjectResolver> = Box::new(NoteResolver);
    contributions.add(resolver);
}

/// [`SearchNotes`] with a `viewer` share role on `notes/note`.
pub struct SearchSharedNotes;

impl stube_sdk::Module for SearchSharedNotes {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_notes_with_resolver(contributions, Arc::new(EmptyNotes), note_type(true));
        Ok(())
    }
}

/// [`SearchSummaryNotes`] with a `viewer` share role on `notes/note`.
pub struct SearchSharedSummaryNotes;

impl stube_sdk::Module for SearchSharedSummaryNotes {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_summary_notes(contributions, "notes/note", true);
        Ok(())
    }
}

/// A search-capable fixture module whose `notes/note` type renders search hits through
/// search-only summaries and has no `ObjectResolver`.
pub struct SearchSummaryNotes;

impl stube_sdk::Module for SearchSummaryNotes {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_summary_notes(contributions, "notes/note", false);
        Ok(())
    }
}

/// Like [`SearchSummaryNotes`], but its summaries name the type `notes/other` for the
/// exact ids they were asked about.
pub struct SearchWrongTypeNotes;

impl stube_sdk::Module for SearchWrongTypeNotes {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_summary_notes(contributions, "notes/other", false);
        Ok(())
    }
}

fn contribute_summary_notes(
    contributions: &mut stube_sdk::Contributions,
    kind: &'static str,
    shareable: bool,
) {
    use stube_sdk::search::SearchSource;

    contributions.add(note_type(shareable));
    contributions.add(
        SearchSource::new("notes/note", Arc::new(EmptyNotes))
            .summaries(Arc::new(NoteSummaries { kind })),
    );
}

struct NoteSummaries {
    kind: &'static str,
}

impl stube_sdk::search::SearchSummaries for NoteSummaries {
    fn object_type(&self) -> &'static str {
        "notes/note"
    }

    fn summaries<'a>(
        &'a self,
        _ctx: &'a stube_sdk::ModuleCtx,
        _scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<stube_sdk::ObjectSummary>, stube_sdk::Problem>> {
        Box::pin(async move {
            Ok(ids
                .iter()
                .map(|id| {
                    stube_sdk::ObjectSummary::new(
                        id.clone(),
                        self.kind,
                        "Summarized note",
                        "note",
                        stube_sdk::time::OffsetDateTime::UNIX_EPOCH,
                        format!("/notes/note/{}", id.uuid()),
                    )
                })
                .collect())
        })
    }
}

/// A search-capable fixture module with a registered `clip-vit-b32` query embedder.
pub struct SearchNotesWithEmbedder;

impl stube_sdk::Module for SearchNotesWithEmbedder {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        use stube_sdk::search::QueryEmbedder;

        <SearchNotes as stube_sdk::Module>::contribute(&SearchNotes, contributions)?;
        let embedder: Box<dyn QueryEmbedder> = Box::new(ClipEmbedder);
        contributions.add(embedder);
        Ok(())
    }
}

/// A search-capable fixture module whose notes have vectors and whose worker is stopped.
pub struct SearchNotesWithStoppedWorker;

impl stube_sdk::Module for SearchNotesWithStoppedWorker {
    fn manifest(&self) -> stube_sdk::Manifest {
        <SearchNotes as stube_sdk::Module>::manifest(&SearchNotes)
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        contribute_notes_with_vectors(contributions, Box::new(StoppedWorker));
        Ok(())
    }
}

/// [`SearchNotes`] whose notes have vectors in the space of `embedder`. The source declares
/// the space, as a module must before it can index a vector.
pub fn contribute_notes_with_vectors(
    contributions: &mut stube_sdk::Contributions,
    embedder: Box<dyn stube_sdk::search::QueryEmbedder>,
) {
    use stube_sdk::search::SearchSource;

    contributions.add(note_type(false));
    contributions
        .add(SearchSource::new("notes/note", Arc::new(EmptyNotes)).space(embedder.space()));
    let resolver: Box<dyn stube_sdk::ObjectResolver> = Box::new(NoteResolver);
    contributions.add(resolver);
    contributions.add(embedder);
}

struct StoppedWorker;

impl stube_sdk::search::QueryEmbedder for StoppedWorker {
    fn space(&self) -> stube_sdk::search::EmbeddingSpace {
        ClipEmbedder.space()
    }

    fn embed_query<'a>(
        &'a self,
        _text: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<f32>, stube_sdk::search::SearchError>> {
        Box::pin(async {
            Err(stube_sdk::search::SearchError::Storage(
                "ml-unavailable".to_owned(),
            ))
        })
    }
}

struct ClipEmbedder;

impl stube_sdk::search::QueryEmbedder for ClipEmbedder {
    fn space(&self) -> stube_sdk::search::EmbeddingSpace {
        stube_sdk::search::EmbeddingSpace::new("clip-vit-b32", 768, 0.3)
    }

    fn embed_query<'a>(
        &'a self,
        _text: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<f32>, stube_sdk::search::SearchError>> {
        Box::pin(async { Ok(vec![0.0; 768]) })
    }
}

struct EmptyNotes;

impl stube_sdk::search::DocumentSource for EmptyNotes {
    fn page<'a>(
        &'a self,
        _scope: &'a TxScope,
        _cursor: Option<String>,
    ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::search::DocumentPage, stube_sdk::Problem>> {
        Box::pin(async { Ok(stube_sdk::search::DocumentPage::new(Vec::new(), None)) })
    }
}

struct BlockingNotes {
    gate: Arc<ReindexGate>,
}

impl stube_sdk::search::DocumentSource for BlockingNotes {
    fn page<'a>(
        &'a self,
        _scope: &'a TxScope,
        _cursor: Option<String>,
    ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::search::DocumentPage, stube_sdk::Problem>> {
        let gate = Arc::clone(&self.gate);
        Box::pin(async move {
            gate.started.notify_one();
            gate.release.notified().await;
            Ok(stube_sdk::search::DocumentPage::new(Vec::new(), None))
        })
    }
}

/// A note the fixture resolver cannot read, as for a deleted or unavailable object.
pub const UNAVAILABLE_NOTE: Uuid = Uuid::from_u128(0x0000_0000_0000_7000_8000_0000_0000_dead);

struct NoteResolver;

impl stube_sdk::ObjectResolver for NoteResolver {
    fn object_type(&self) -> &'static str {
        "notes/note"
    }

    fn resolve<'a>(
        &'a self,
        _ctx: &'a stube_sdk::ModuleCtx,
        _scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<stube_sdk::ObjectSummary>, stube_sdk::Problem>> {
        Box::pin(async move {
            if ids.iter().any(|id| id.uuid() == UNAVAILABLE_NOTE) {
                return Err(stube_sdk::Problem::core(stube_sdk::CoreProblem::NotReady));
            }
            Ok(ids
                .iter()
                .map(|id| {
                    stube_sdk::ObjectSummary::new(
                        id.clone(),
                        "notes/note",
                        "Search note",
                        "note",
                        stube_sdk::time::OffsetDateTime::now_utc(),
                        format!("/notes/note/{}", id.uuid()),
                    )
                })
                .collect())
        })
    }
}

/// One HTTP/1.1 response.
pub struct Reply {
    /// The status.
    pub status: u16,
    /// The body, parsed as JSON (`Null` when empty).
    pub body: Value,
    /// Original response bytes, including non-UTF-8 downloads.
    pub bytes: Vec<u8>,
    /// The body as text.
    pub text: String,
    /// Response headers, lowercased by name.
    pub headers: std::collections::BTreeMap<String, String>,
}

impl Reply {
    /// Whether the gateway marked the response as an idempotency replay.
    #[must_use]
    pub fn idempotency_replayed(&self) -> bool {
        self.headers
            .get("idempotency-replayed")
            .is_some_and(|value| value == "true")
    }

    /// The problem type of an error, when the body is an RFC 9457 document.
    #[must_use]
    pub fn problem(&self) -> &str {
        self.body["type"].as_str().unwrap_or_default()
    }

    /// The tool result's `structuredContent`.
    #[must_use]
    pub fn structured(&self) -> &Value {
        &self.body["result"]["structuredContent"]
    }

    /// The tool result's `_meta["dev.stube/problem"]`.
    #[must_use]
    pub fn tool_problem(&self) -> &Value {
        &self.body["result"]["_meta"]["dev.stube/problem"]
    }
}

/// The server's active signing key.
async fn signing_key(db: &TestDb, dir: &TempDir) -> stube_identity::tokens::keys::ActiveKey {
    use stube_identity::tokens::keys;

    let ring = stube_db::master_key::open_key_ring(db.db(), &dir.path().join("data/master.key"))
        .await
        .unwrap();
    keys::SigningKeys::new(
        db.db().clone(),
        Arc::new(stube_db::sealer::PgSealer::new(ring)),
        Arc::new(stube_identity::clock::SystemClock),
    )
    .active(keys::KeyAlg::EdDSA)
    .await
    .unwrap()
}

/// An access token for `account`.
fn token(
    key: &stube_identity::tokens::keys::ActiveKey,
    addr: &str,
    account: AccountId,
    household: HouseholdId,
    scopes: &str,
    kind: &str,
    audience: &str,
) -> String {
    use stube_identity::tokens::jwt;

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = serde_json::json!({
        "iss": format!("http://{addr}"), "sub": account.to_string(),
        "aud": format!("http://{addr}{audience}"), "exp": now + 600, "iat": now,
        "jti": Uuid::now_v7(), "client_id": CLIENT, "scope": scopes,
        "kind": kind, "sid": Uuid::now_v7(), "auth_time": now,
        "hh": household.to_string(),
    });
    jwt::sign(key, jwt::ACCESS_TYP, &claims).unwrap()
}

/// One HTTP/1.1 request over TCP; `headers` include `Authorization`.
pub(crate) fn request(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Reply {
    request_bytes(
        addr,
        method,
        path,
        headers,
        body.unwrap_or_default().as_bytes(),
    )
}

pub fn request_bytes(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Reply {
    request_within(PATIENCE, addr, method, path, headers, body)
}

/// How long a request waits for the server's next bytes.
const PATIENCE: Duration = Duration::from_secs(10);

fn request_within(
    patience: Duration,
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Reply {
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(patience)).unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    let sent = stream.write_all(body);
    let mut raw = Vec::new();
    let received = stream.read_to_end(&mut raw);
    let gave_up = received.as_ref().is_err_and(|error| {
        matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        )
    });
    assert!(
        !gave_up,
        "no answer within {} s: {method} {path}",
        patience.as_secs()
    );
    // A server can reject an oversized upload and close while the client is
    // still writing. Only a complete 413 can explain that early disconnect.
    let reply = split_response(&raw);
    for error in sent.err().into_iter().chain(received.err()) {
        assert!(
            matches!(
                error.kind(),
                std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
            ),
            "HTTP exchange failed: {error}"
        );
        assert_eq!(reply.status, 413, "HTTP exchange failed: {error}");
        assert_eq!(
            reply
                .headers
                .get("content-length")
                .and_then(|length| length.parse::<usize>().ok()),
            Some(reply.bytes.len()),
            "incomplete rejection: {error}"
        );
    }
    reply
}

/// Splits a raw HTTP response into status, headers and body.
fn split_response(raw: &[u8]) -> Reply {
    let end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .unwrap();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let bytes = raw[end + 4..].to_vec();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let body = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    Reply {
        status,
        body,
        bytes,
        text,
        headers,
    }
}

/// The contributions of the compiled-in modules, for the coverage tests.
pub fn contributions() -> stube_sdk::contributions::AllContributions {
    server::contributions_for(vec![Box::new(Demo::new())]).unwrap()
}

/// Every contributed tool's full name.
pub fn tool_names() -> Vec<String> {
    contributions()
        .get::<ToolSpec>()
        .map(|(module, tool)| format!("{module}_{}", tool.action))
        .collect()
}

/// Every contributed tool with its owner.
pub fn tools() -> Vec<(&'static str, ToolSpec)> {
    contributions()
        .get::<ToolSpec>()
        .map(|(module, tool)| (module, tool.clone()))
        .collect()
}

/// The extra scopes of the route a tool mirrors, if there is one.
pub fn route_extra_scopes(owner: &str, tool: &ToolSpec) -> Option<Vec<String>> {
    let counterpart = tool.rest_counterpart.as_ref()?;
    contributions()
        .get::<RouteSpec>()
        .find(|(module, route)| {
            *module == owner
                && route.path == counterpart.path
                && route.method.as_str() == counterpart.method
        })
        .map(|(_, route)| route.meta.extra_scopes.clone())
}

/// Drops the fields that differ between two calls for the same object.
pub fn project(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("updated_at");
            for value in map.values_mut() {
                project(value);
            }
        }
        Value::Array(items) => {
            for item in items {
                project(item);
            }
        }
        _ => {}
    }
}

/// A demo item created over REST.
pub fn create_item(fixture: &Fixture, token: &str, name: &str) -> Value {
    let created = fixture.rest(
        token,
        "POST",
        "/api/demo/v1/items",
        Some(json!({"name": name})),
    );
    assert_eq!(created.status, 201, "{}", created.text);
    created.body
}

/// The ID of a demo item as a global id.
pub fn item_id(item: &Value) -> GlobalId {
    item["id"].as_str().unwrap().parse().unwrap()
}
