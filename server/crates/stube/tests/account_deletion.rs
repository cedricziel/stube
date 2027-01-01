//! Deleting an account removes every row that references it, while the MCP audit keeps
//! its entries (issue #3550).
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

use std::collections::BTreeSet;

use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_identity::accounts::{Accounts, NewAccount};
use stube_sdk::db::sqlx::{self, AssertSqlSafe, Connection as _};
use stube_sdk::{AccountId, HouseholdId, Module, Role};

/// Every foreign key that references `core.accounts` on main. The test compares this
/// list with `pg_constraint`, so a new reference fails here until the test fills a row.
const REFERENCES: [(&str, &str); 18] = [
    ("core.app_passwords", "account_id"),
    ("core.authorization_codes", "account_id"),
    ("core.authz_held_tuples", "subject_id"),
    ("core.consent_grants", "account_id"),
    ("core.device_authorizations", "account_id"),
    ("core.device_setups", "account_id"),
    ("core.federated_identities", "account_id"),
    ("core.mcp_approvals", "account_id"),
    ("core.memberships", "account_id"),
    ("core.oauth_clients", "service_account_id"),
    ("core.passkeys", "account_id"),
    ("core.password_credentials", "account_id"),
    ("core.personal_access_tokens", "account_id"),
    ("core.recovery_codes", "account_id"),
    ("core.refresh_families", "account_id"),
    ("core.sessions", "account_id"),
    ("core.web_handoffs", "account_id"),
    ("core.web_sessions", "account_id"),
];

fn module_sources() -> Vec<MigrationSource> {
    let modules: Vec<Box<dyn Module>> = vec![
        #[cfg(feature = "calendar")]
        Box::new(stube_calendar::Calendar::default()),
        #[cfg(feature = "contacts")]
        Box::new(stube_contacts::Contacts::default()),
        #[cfg(feature = "files")]
        Box::new(stube_files::Files::default()),
        #[cfg(feature = "music")]
        Box::new(stube_music::Music::default()),
        #[cfg(feature = "photos")]
        Box::new(stube_photos::Photos::with_intelligence(
            stube_photos::reading::Reading::build,
        )),
        #[cfg(feature = "tables")]
        Box::new(stube_tables::Tables::default()),
        #[cfg(feature = "tasks")]
        Box::new(stube_tasks::Tasks::default()),
        #[cfg(feature = "workflows")]
        Box::new(stube_workflows::Workflows::default()),
    ];
    modules
        .iter()
        .map(|module| MigrationSource::module(module.manifest().id, module.migrations()))
        .collect()
}

async fn migrate_full_schema(db: &stube_db::Db) {
    let mut sources = vec![
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_web::migrations(),
        stube_authz::migrations(),
        stube_jobs::migrations(),
        stube_search::migrations(),
        stube_gateway::migrations(),
        stube_blobs::migrations(),
        stube_thumbnails::migrations(),
        stube_mcp::migrations(),
        stube_notify::migrations(),
    ];
    sources.extend(module_sources());
    migrate(db, &sources).await.unwrap();
}

async fn foreign_keys_to_accounts(admin: &mut sqlx::PgConnection) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT n.nspname || '.' || r.relname, a.attname \
         FROM pg_constraint c \
         JOIN pg_class r ON r.oid = c.conrelid \
         JOIN pg_namespace n ON n.oid = r.relnamespace \
         CROSS JOIN LATERAL unnest(c.conkey) AS k(attnum) \
         JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.attnum \
         WHERE c.contype = 'f' AND c.confrelid = 'core.accounts'::regclass \
         ORDER BY 1, 2",
    )
    .fetch_all(admin)
    .await
    .unwrap()
}

async fn create_account(accounts: &Accounts, username: &str) -> AccountId {
    accounts
        .create(NewAccount::person(username, username))
        .await
        .unwrap()
        .id
}

/// Inserts one valid row in every table that references `account`, plus active and
/// revoked approvals in `home` and `other_home` and an audit row.
async fn seed_rows(
    admin: &mut sqlx::PgConnection,
    account: AccountId,
    other: AccountId,
    home: HouseholdId,
    other_home: HouseholdId,
) {
    let account = account.uuid();
    let other = other.uuid();
    let home = home.uuid();
    let other_home = other_home.uuid();
    let sql = format!(
        r"
INSERT INTO core.password_credentials (account_id, phc, totp_secret_sealed, updated_at) VALUES ('{account}', 'phc', decode('01', 'hex'), now());
INSERT INTO core.recovery_codes (account_id, code_mac) VALUES ('{account}', decode('01', 'hex'));
INSERT INTO core.passkeys (id, account_id, credential_id, passkey, name, sign_count, created_at) VALUES (gen_random_uuid(), '{account}', decode('02', 'hex'), '{{}}'::jsonb, 'laptop', 0, now());
INSERT INTO core.sessions (id, token_hash, account_id, amr, auth_time, csrf_secret, created_at, last_seen_at) VALUES (gen_random_uuid(), decode('03', 'hex'), '{account}', '{{}}'::text[], now(), decode('04', 'hex'), now(), now());
INSERT INTO core.app_passwords (id, token_hash, prefix, account_id, household_id, name, scopes, created_at) VALUES (gen_random_uuid(), decode('05', 'hex'), 'stube_app', '{account}', '{home}', 'dav', ARRAY['core:read']::text[], now());
INSERT INTO core.personal_access_tokens (id, token_hash, prefix, account_id, household_id, name, resource, scopes, expires_at, created_at) VALUES (gen_random_uuid(), decode('06', 'hex'), 'stube_pat', '{account}', '{home}', 'pat', '/api', ARRAY['core:read']::text[], now() + interval '1 day', now());
INSERT INTO core.identity_providers (id, slug, display_name, issuer, client_id) VALUES (gen_random_uuid(), 'upstream', 'Upstream', 'https://id.example.test', 'client');
INSERT INTO core.federated_identities (id, account_id, provider_id, iss, sub, linked_at) SELECT gen_random_uuid(), '{account}', id, 'https://id.example.test', 'subject-1', now() FROM core.identity_providers WHERE slug = 'upstream';
INSERT INTO core.device_setups (account_id, household_id, session_id, token_hash, name, apps, replaces, created_at, expires_at) VALUES ('{account}', '{home}', gen_random_uuid(), decode('07', 'hex'), 'phone', ARRAY[]::text[], ARRAY[]::uuid[], now(), now() + interval '1 hour');
INSERT INTO core.web_sessions (id, token_hash, account_id, household_id, csrf_secret, created_at, last_seen_at, idle_expires_at, absolute_expires_at) VALUES (gen_random_uuid(), decode(repeat('08', 32), 'hex'), '{account}', '{home}', decode(repeat('09', 32), 'hex'), now(), now(), now() + interval '1 hour', now() + interval '1 day');
INSERT INTO core.web_handoffs (code_hash, account_id, household_id, parent_sid, scopes, expires_at) VALUES (decode(repeat('0a', 32), 'hex'), '{account}', '{home}', gen_random_uuid(), ARRAY['core:read']::text[], now() + interval '1 minute');
INSERT INTO core.authz_held_tuples (id, household_id, object_type, object_id, relation, subject_type, subject_id) VALUES (gen_random_uuid(), '{home}', 'core/household', '{home}', 'owner', 'core/account', '{account}');
INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, auth_method, service_account_id, created_at) VALUES ('svc-client', 'first_party', 'Service', ARRAY[]::text[], ARRAY[]::text[], 'none', '{account}', now());
INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, auth_method, created_at) VALUES ('app-client', 'dynamic', 'Agent', ARRAY['http://127.0.0.1/cb']::text[], ARRAY['authorization_code', 'refresh_token']::text[], 'none', now());
INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, scopes, updated_at) VALUES ('{account}', 'app-client', '{home}', 'mcp', ARRAY['core:read']::text[], now());
INSERT INTO core.authorization_codes (code_hash, client_id, account_id, household_id, redirect_uri, code_challenge, resource, scopes, session_id, auth_time, expires_at) VALUES (decode('0b', 'hex'), 'app-client', '{account}', '{home}', 'http://127.0.0.1/cb', 'challenge', 'http://127.0.0.1/mcp', ARRAY['core:read']::text[], gen_random_uuid(), now(), now() + interval '10 minutes');
INSERT INTO core.refresh_families (id, client_id, account_id, household_id, resource, scopes, auth_time, created_at, absolute_expires_at) VALUES (gen_random_uuid(), 'app-client', '{account}', '{home}', 'http://127.0.0.1/mcp', ARRAY['core:read']::text[], now(), now(), now() + interval '1 day');
INSERT INTO core.device_authorizations (device_code_hash, user_code, client_id, scopes, resource, interval_s, expires_at, status, account_id, household_id) VALUES (decode('0c', 'hex'), 'USERCODE', 'app-client', ARRAY['core:read']::text[], 'http://127.0.0.1/mcp', 5, now() + interval '5 minutes', 'approved', '{account}', '{home}');
INSERT INTO core.mcp_approvals (id, household_id, account_id, client_id, scopes, tool_snapshot) VALUES (gen_random_uuid(), '{home}', '{account}', 'agent', ARRAY['core:read']::text[], ARRAY['core_whoami']::text[]);
INSERT INTO core.mcp_approvals (id, household_id, account_id, client_id, scopes, tool_snapshot, revoked_at) VALUES (gen_random_uuid(), '{other_home}', '{account}', 'agent', ARRAY['core:read']::text[], ARRAY['core_whoami']::text[], now());
INSERT INTO core.mcp_approvals (id, household_id, account_id, client_id, scopes, tool_snapshot) VALUES (gen_random_uuid(), '{home}', '{other}', 'other-agent', ARRAY['core:read']::text[], ARRAY['core_whoami']::text[]);
INSERT INTO core.mcp_audit (id, household_id, account_id, client_id, tool, outcome, protocol_version, duration_ms) VALUES (gen_random_uuid(), '{home}', '{account}', 'agent', 'core_whoami', 'ok', '2026-07-28', 3);
"
    );
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(&mut *admin)
        .await
        .unwrap();
}

async fn pointing_rows(
    admin: &mut sqlx::PgConnection,
    table: &str,
    column: &str,
    account: AccountId,
) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM {table} WHERE {column} = $1"
    )))
    .bind(account)
    .fetch_one(admin)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_an_account_removes_every_row_that_points_to_it() {
    let test_db = TestDb::new().await.unwrap();
    migrate_full_schema(test_db.db()).await;
    let accounts = Accounts::new(test_db.db().clone());
    let target = create_account(&accounts, "target").await;
    let other = create_account(&accounts, "other").await;
    accounts.set_instance_admin(other, true).await.unwrap();

    let home = accounts.create_household(target, "Home").await.unwrap().id;
    accounts.add_member(home, other, Role::Owner).await.unwrap();
    let other_home = accounts
        .create_household(other, "Other Home")
        .await
        .unwrap()
        .id;
    accounts
        .add_member(other_home, target, Role::Member)
        .await
        .unwrap();

    let mut admin = sqlx::PgConnection::connect(test_db.admin_url())
        .await
        .unwrap();
    let catalog: BTreeSet<(String, String)> = foreign_keys_to_accounts(&mut admin)
        .await
        .into_iter()
        .collect();
    let listed: BTreeSet<(String, String)> = REFERENCES
        .iter()
        .map(|(table, column)| ((*table).to_owned(), (*column).to_owned()))
        .collect();
    let missing: Vec<_> = catalog.difference(&listed).collect();
    assert!(
        missing.is_empty(),
        "foreign keys to core.accounts missing from this test's fixture list: {missing:?}; \
         add a valid row for each of them to this test and to REFERENCES"
    );
    let extra: Vec<_> = listed.difference(&catalog).collect();
    assert!(
        extra.is_empty(),
        "this test lists references to core.accounts that the schema does not have: {extra:?}"
    );

    seed_rows(&mut admin, target, other, home, other_home).await;

    for (table, column) in REFERENCES {
        assert!(
            pointing_rows(&mut admin, table, column, target).await >= 1,
            "the fixture left {table}.{column} empty for the account"
        );
    }

    accounts.delete(target).await.unwrap();

    for (table, column) in REFERENCES {
        assert_eq!(
            pointing_rows(&mut admin, table, column, target).await,
            0,
            "{table}.{column} still points to the deleted account"
        );
    }
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.mcp_approvals \
         WHERE account_id = $1 AND revoked_at IS NULL",
    )
    .bind(other)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(kept, 1, "another account's approval was deleted");
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.mcp_audit WHERE account_id = $1")
            .bind(target)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(audits, 1, "the deleted account's audit entry did not stay");
}
