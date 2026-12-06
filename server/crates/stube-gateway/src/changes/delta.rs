//! `/changes` through the gateway: a test module's handler answers with
//! `Changes::since` and a filter that hides `secret` objects from guests, as a module
//! passes its per-object `view` check.

use std::sync::Arc;

use axum::Json;
use axum::extract::Query;
use axum::routing::get;
use http::{Method, StatusCode};
use stube_db::ModuleTxSource;
use stube_db::testing::TestDb;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{
    BoxFuture, ChangeFilter, ChangeKind, ChangeSet, Changes, GlobalId, HouseholdId, Principal,
    Problem, Role, RouteSpec, SyncState,
};

use super::{PgChanges, ZeroEpoch};
use crate::testing::{
    FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, ctx, household, household_tx,
    migrated, sealer, send, user,
};
use crate::{RouteTable, Verifiers, with_error_rendering};

const COLLECTION: &str = "files/folder:0190a3d8-0000-7000-8000-000000000002";

/// Guests see no `secret` objects, now or before they were destroyed.
struct NoSecretsForGuests;

impl NoSecretsForGuests {
    fn keep(principal: &Principal, ids: &[GlobalId]) -> Vec<GlobalId> {
        ids.iter()
            .filter(|id| {
                principal.membership_role() != Some(Role::Guest) || id.type_name() != "secret"
            })
            .cloned()
            .collect()
    }
}

impl ChangeFilter for NoSecretsForGuests {
    fn visible<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
        Box::pin(async move { Ok(Self::keep(principal, ids)) })
    }

    fn was_visible<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
        Box::pin(async move { Ok(Self::keep(principal, ids)) })
    }
}

#[derive(serde::Deserialize)]
struct Since {
    since: String,
    max_changes: u32,
}

/// The module's `GET /changes`.
async fn list_changes(
    service: Arc<(PgChanges, ModuleTxSource)>,
    principal: HouseholdPrincipal,
    Query(query): Query<Since>,
) -> Result<Json<ChangeSet>, Problem> {
    let (changes, source) = &*service;
    let mut tx = source.begin(&TxScope::from_principal(&principal)?).await?;
    let set = changes
        .since(
            &mut tx,
            &principal,
            COLLECTION,
            &SyncState::new(query.since),
            query.max_changes,
            &NoSecretsForGuests,
        )
        .await?;
    tx.commit().await?;
    Ok(Json(set))
}

/// A household with a member and a guest, its change log and the gateway in front.
struct Setup {
    db: TestDb,
    changes: PgChanges,
    home: HouseholdId,
    alice: Principal,
    guest: Principal,
    app: axum::Router,
}

impl Setup {
    async fn new() -> Self {
        let db = migrated().await;
        let home = household(&db, "home").await;
        let changes = PgChanges::new(sealer(), Arc::new(ZeroEpoch));
        let member = |jti: &str, role| {
            user(jti, &["files:read"])
                .with_household_id(home)
                .with_membership_role(role)
        };
        let (alice, guest) = (member("alice", Role::Member), member("guest", Role::Guest));
        let verifiers = Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept("alice", alice.clone())
                    .accept("guest", guest.clone()),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        let service = Arc::new((
            changes.clone(),
            ModuleTxSource::new(db.db().clone(), "files").unwrap(),
        ));
        let module = TestModule::new("files", move |c| {
            let service = Arc::clone(&service);
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/changes",
                get(move |principal, query| list_changes(Arc::clone(&service), principal, query)),
                Operation::new(),
            ));
        });
        let app = with_error_rendering(
            RouteTable::build(&contributions(vec![module]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    &crate::testing::idempotency(),
                ),
        );
        Self {
            db,
            changes,
            home,
            alice,
            guest,
            app,
        }
    }

    async fn record(&self, changes: &[(GlobalId, ChangeKind)]) {
        let mut tx = household_tx(&self.db, self.home).await;
        self.changes
            .record(&mut tx, COLLECTION, changes)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn state(&self, jti: &str) -> SyncState {
        let principal = if jti == "guest" {
            &self.guest
        } else {
            &self.alice
        };
        let mut tx = household_tx(&self.db, self.home).await;
        self.changes
            .state(&mut tx, principal, COLLECTION)
            .await
            .unwrap()
    }

    /// `GET /changes` as `jti`: the delta's ids and `has_more`, and `new_state`.
    async fn since(&self, jti: &str, state: &SyncState, max: u32) -> (Delta, SyncState) {
        let (status, _, body) = send(
            self.app.clone(),
            "GET",
            &format!(
                "/api/files/v1/changes?since={}&max_changes={max}",
                state.as_str()
            ),
            &[("authorization", &format!("Bearer {jti}"))],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let set: serde_json::Value = serde_json::from_str(&body).unwrap();
        let ids = |key: &str| -> Vec<String> { serde_json::from_value(set[key].clone()).unwrap() };
        (
            Delta {
                created: ids("created"),
                updated: ids("updated"),
                destroyed: ids("destroyed"),
                has_more: set["has_more"].as_bool().unwrap(),
            },
            SyncState::new(set["new_state"].as_str().unwrap()),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Delta {
    created: Vec<String>,
    updated: Vec<String>,
    destroyed: Vec<String>,
    has_more: bool,
}

fn object(ty: &str) -> GlobalId {
    GlobalId::from_parts("files", ty, uuid::Uuid::now_v7()).unwrap()
}

fn strings(ids: &[&GlobalId]) -> Vec<String> {
    ids.iter().map(ToString::to_string).collect()
}

#[tokio::test]
async fn hidden_created_updated_and_destroyed_ids_are_omitted() {
    let setup = Setup::new().await;
    let (updated, destroyed) = (object("secret"), object("secret"));
    setup
        .record(&[
            (updated.clone(), ChangeKind::Created),
            (destroyed.clone(), ChangeKind::Created),
        ])
        .await;
    let (guest, alice) = (setup.state("guest").await, setup.state("alice").await);
    let created = object("secret");
    setup
        .record(&[(created.clone(), ChangeKind::Created)])
        .await;
    setup
        .record(&[
            (updated.clone(), ChangeKind::Updated),
            (destroyed.clone(), ChangeKind::Destroyed),
        ])
        .await;

    let (delta, _) = setup.since("guest", &guest, 500).await;
    assert_eq!(
        delta,
        Delta {
            created: vec![],
            updated: vec![],
            destroyed: vec![],
            has_more: false,
        }
    );
    // A member sees all three.
    let (delta, _) = setup.since("alice", &alice, 500).await;
    assert_eq!(
        (delta.created, delta.updated, delta.destroyed),
        (
            strings(&[&created]),
            strings(&[&updated]),
            strings(&[&destroyed])
        )
    );
}

#[tokio::test]
async fn visible_and_hidden_updates_in_one_delta_return_only_visible() {
    let setup = Setup::new().await;
    let (plain, hidden) = (object("file"), object("secret"));
    setup
        .record(&[
            (plain.clone(), ChangeKind::Created),
            (hidden.clone(), ChangeKind::Created),
        ])
        .await;
    let state = setup.state("guest").await;
    setup
        .record(&[
            (plain.clone(), ChangeKind::Updated),
            (hidden, ChangeKind::Updated),
        ])
        .await;

    let (delta, _) = setup.since("guest", &state, 500).await;

    assert_eq!(delta.updated, strings(&[&plain]));
}

#[tokio::test]
async fn destroyed_visible_object_is_reported() {
    let setup = Setup::new().await;
    let plain = object("file");
    setup.record(&[(plain.clone(), ChangeKind::Created)]).await;
    let state = setup.state("guest").await;
    setup
        .record(&[(plain.clone(), ChangeKind::Destroyed)])
        .await;

    let (delta, _) = setup.since("guest", &state, 500).await;

    assert_eq!(delta.destroyed, strings(&[&plain]));
}

#[tokio::test]
async fn filtered_page_keeps_has_more_and_new_state() {
    let setup = Setup::new().await;
    let state = setup.state("guest").await;
    setup
        .record(&[
            (object("secret"), ChangeKind::Created),
            (object("secret"), ChangeKind::Created),
        ])
        .await;
    let (a, b) = (object("file"), object("file"));
    setup
        .record(&[
            (a.clone(), ChangeKind::Created),
            (b.clone(), ChangeKind::Created),
        ])
        .await;

    // The first page holds only the hidden transaction: empty, but more follow.
    let (first, next) = setup.since("guest", &state, 2).await;
    assert_eq!(
        first,
        Delta {
            created: vec![],
            updated: vec![],
            destroyed: vec![],
            has_more: true,
        }
    );
    let (second, _) = setup.since("guest", &next, 2).await;
    let mut expected = strings(&[&a, &b]);
    expected.sort();
    assert_eq!((second.created, second.has_more), (expected, false));
}
