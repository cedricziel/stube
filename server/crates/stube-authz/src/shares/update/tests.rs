use axum::http::HeaderMap;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::{CoreProblem, HouseholdId, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use super::{Expiry, ShareUpdate, require_if_match, update};
use crate::http::ApiHandle;
use crate::shares::tests::{
    Catalog, account, engine, folder, grant, handle, if_match, owner, request,
};
use crate::shares::{Audience, ShareItem, ShareQuery, create, list, revoke};
use crate::test_support::{Fixture, context, test_schema};

/// A folder its owner shares with Bob as `viewer`.
struct World {
    fx: Fixture,
    household: HouseholdId,
    folder: ObjectRef,
    owner: Principal,
    bob: Principal,
    ctx: ModuleCtx,
    api: ApiHandle,
    share: ShareItem,
}

impl World {
    async fn new() -> Self {
        let fx = Fixture::new().await;
        let household = fx.household("H").await;
        let folder = folder();
        let owner = owner(&fx, household, &folder).await;
        let bob = fx.member(household, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&folder]));
        let share = create(
            &ctx,
            api.get().unwrap(),
            &owner,
            &request(&folder, &account(&bob), "viewer"),
        )
        .await
        .unwrap();
        Self {
            fx,
            household,
            folder,
            owner,
            bob,
            ctx,
            api,
            share,
        }
    }

    async fn change(&self, share: &ShareItem, change: &ShareUpdate) -> Result<ShareItem, Problem> {
        self.change_as(&self.owner, share, change).await
    }

    async fn change_as(
        &self,
        principal: &Principal,
        share: &ShareItem,
        change: &ShareUpdate,
    ) -> Result<ShareItem, Problem> {
        let api = self.api.get().unwrap();
        let if_match = if_match(&share.etag).await;
        update(&self.ctx, api, principal, &share.id, &if_match, change).await
    }

    async fn revoke(&self) {
        let api = self.api.get().unwrap();
        revoke(&self.ctx, api, &self.owner, &self.share.id)
            .await
            .unwrap();
    }

    async fn listed(&self) -> Vec<ShareItem> {
        let query = ShareQuery {
            object: Some(self.folder.to_string()),
            ..ShareQuery::default()
        };
        list(&self.ctx, self.api.get().unwrap(), &self.owner, &query)
            .await
            .unwrap()
            .items
    }

    /// Waits until another connection of this database waits for a lock.
    async fn until_one_waits(&self) {
        for _ in 0..500 {
            let mut tx = self.fx.test_db.db().instance_tx().await.unwrap();
            let waiting: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted)")
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            tx.rollback().await.unwrap();
            if waiting {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("nothing waited for the lock");
    }
}

fn role(role: &str) -> ShareUpdate {
    ShareUpdate {
        role: Some(role.to_owned()),
        ..ShareUpdate::default()
    }
}

fn code(problem: &Problem) -> &str {
    problem.type_uri()
}

#[tokio::test]
async fn a_role_change_keeps_the_share_and_its_expiry() {
    let w = World::new().await;
    let mut dated = request(&w.folder, &account(&w.bob), "viewer");
    dated.expires_at = Some("2099-01-01T00:00:00Z".to_owned());
    let share = create(&w.ctx, w.api.get().unwrap(), &w.owner, &dated)
        .await
        .unwrap();

    let changed = w.change(&share, &role("editor")).await.unwrap();

    assert_eq!(changed.id, w.share.id);
    assert_eq!(changed.role, "editor");
    assert_eq!(changed.expires_at.as_deref(), Some("2099-01-01T00:00:00Z"));
    assert_ne!(changed.etag, share.etag);
    let listed = w.listed().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].etag, changed.etag);
    let mut tx = w.fx.tx(w.household).await;
    let check = engine().check(&mut tx, &w.bob, "edit", &w.folder).await;
    assert!(check.unwrap());
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn read_remove_then_change_leaves_no_share() {
    let w = World::new().await;
    let read = w.listed().await.remove(0);
    w.revoke().await;

    let problem = w.change(&read, &role("editor")).await.unwrap_err();

    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());
    assert!(w.listed().await.is_empty());
}

#[tokio::test]
async fn a_change_that_waits_for_a_removal_leaves_no_share() {
    let w = World::new().await;
    let key = stube_sdk::authz::TupleKey::new(
        w.folder.clone(),
        "viewer",
        SubjectRef::new("core/account", w.bob.account_id().unwrap().uuid()),
    );
    let mut removal = w.fx.tx(w.household).await;
    crate::write::write(&mut removal, &test_schema(), &w.owner, &[], &[key])
        .await
        .unwrap();

    let editor = role("editor");
    let (changed, ()) = tokio::join!(w.change(&w.share, &editor), async {
        w.until_one_waits().await;
        removal.commit().await.unwrap();
    });

    let problem = changed.unwrap_err();
    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());
    assert!(w.listed().await.is_empty());
}

#[tokio::test]
async fn a_removal_that_waits_for_a_role_change_removes_the_share() {
    let w = World::new().await;
    let mut promotion = w.fx.tx(w.household).await;
    crate::write::replace_share(
        &mut promotion,
        &test_schema(),
        &w.owner,
        &w.folder,
        &SubjectRef::new("core/account", w.bob.account_id().unwrap().uuid()),
        "editor",
        None,
    )
    .await
    .unwrap();

    tokio::join!(w.revoke(), async {
        w.until_one_waits().await;
        promotion.commit().await.unwrap();
    });

    assert!(w.listed().await.is_empty());
}

#[tokio::test]
async fn a_share_made_again_is_another_share() {
    let w = World::new().await;
    w.revoke().await;
    let again = request(&w.folder, &account(&w.bob), "viewer");
    create(&w.ctx, w.api.get().unwrap(), &w.owner, &again)
        .await
        .unwrap();

    let problem = w.change(&w.share, &role("editor")).await.unwrap_err();

    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());
    assert_eq!(w.listed().await[0].role, "viewer");
}

#[tokio::test]
async fn a_share_changed_since_it_was_read_is_left_alone() {
    let w = World::new().await;
    w.change(&w.share, &role("editor")).await.unwrap();

    let forever = ShareUpdate {
        expires_at: Expiry::At("2099-01-01T00:00:00Z".to_owned()),
        ..ShareUpdate::default()
    };
    let problem = w.change(&w.share, &forever).await.unwrap_err();

    assert_eq!(code(&problem), CoreProblem::PreconditionFailed.type_uri());
    let listed = w.listed().await;
    assert_eq!(listed[0].role, "editor");
    assert_eq!(listed[0].expires_at, None);
}

#[test]
fn a_change_needs_if_match() {
    let problem = require_if_match(&HeaderMap::new()).unwrap_err();

    assert_eq!(code(&problem), CoreProblem::PreconditionFailed.type_uri());
}

#[tokio::test]
async fn an_expiry_is_kept_set_or_cleared() {
    let keep: ShareUpdate = serde_json::from_str(r#"{"role":"editor"}"#).unwrap();
    let clear: ShareUpdate = serde_json::from_str(r#"{"expires_at":null}"#).unwrap();
    let set: ShareUpdate =
        serde_json::from_str(r#"{"expires_at":"2099-01-01T00:00:00Z"}"#).unwrap();
    assert_eq!(keep.expires_at, Expiry::Keep);
    let w = World::new().await;

    let dated = w.change(&w.share, &set).await.unwrap();
    assert_eq!(dated.expires_at.as_deref(), Some("2099-01-01T00:00:00Z"));
    let permanent = w.change(&dated, &clear).await.unwrap();
    assert_eq!(permanent.expires_at, None);
    assert_eq!(permanent.role, "viewer");
}

#[tokio::test]
async fn the_household_audience_is_kept_or_changed() {
    let w = World::new().await;
    let guest = w.fx.member(w.household, "guest").await;
    let household = ObjectRef::new("core/household", w.household.uuid()).to_string();
    let mut everyone = request(&w.folder, &household, "viewer");
    everyone.audience = Some(Audience::Members);
    let share = create(&w.ctx, w.api.get().unwrap(), &w.owner, &everyone)
        .await
        .unwrap();

    let editor = w.change(&share, &role("editor")).await.unwrap();
    assert_eq!(editor.audience, Some(Audience::Members));
    let to_everyone = ShareUpdate {
        audience: Some(Audience::Everyone),
        ..ShareUpdate::default()
    };
    let wide = w.change(&editor, &to_everyone).await.unwrap();

    assert_eq!(
        (wide.id, wide.audience, wide.role.as_str()),
        (share.id, Some(Audience::Everyone), "editor")
    );
    let mut tx = w.fx.tx(w.household).await;
    let check = engine().check(&mut tx, &guest, "edit", &w.folder).await;
    assert!(check.unwrap());
    tx.rollback().await.unwrap();

    // The other audience has a share of its own again: two would become one.
    let second = create(&w.ctx, w.api.get().unwrap(), &w.owner, &everyone)
        .await
        .unwrap();
    let problem = w.change(&second, &to_everyone).await.unwrap_err();
    assert_eq!(code(&problem), CoreProblem::Conflict.type_uri());
    // A person has no audience.
    let problem = w.change(&w.share, &to_everyone).await.unwrap_err();
    assert_eq!(problem.extensions()["errors"][0]["pointer"], "/audience");
}

#[tokio::test]
async fn a_change_needs_what_sharing_needs() {
    let w = World::new().await;
    // Bob is named by the share and may see the folder, but may not share it.
    let problem = w
        .change_as(&w.bob, &w.share, &role("editor"))
        .await
        .unwrap_err();
    assert_eq!(code(&problem), CoreProblem::Forbidden.type_uri());

    // Somebody who cannot see the folder learns nothing about the share.
    let eve = w.fx.member(w.household, "member").await;
    let problem = w
        .change_as(&eve, &w.share, &role("editor"))
        .await
        .unwrap_err();
    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());

    // A household admin may share it, but not as a role above their own.
    let admin = w.fx.member(w.household, "admin").await;
    let problem = w
        .change_as(&admin, &w.share, &role("editor"))
        .await
        .unwrap_err();
    assert_eq!(code(&problem), CoreProblem::Forbidden.type_uri());

    let problem = w.change(&w.share, &role("superuser")).await.unwrap_err();
    assert_eq!(problem.extensions()["errors"][0]["pointer"], "/role");
    assert_eq!(w.listed().await[0].role, "viewer");
}

#[tokio::test]
async fn another_households_share_is_not_found() {
    let w = World::new().await;
    let other = w.fx.household("Other").await;
    let stranger = owner(&w.fx, other, &w.folder).await;

    let problem = w
        .change_as(&stranger, &w.share, &role("editor"))
        .await
        .unwrap_err();

    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());
    assert_eq!(w.listed().await[0].role, "viewer");
}

#[tokio::test]
async fn only_a_share_can_be_changed() {
    let w = World::new().await;
    grant(&w.fx, w.household, &w.owner, &w.bob, &w.folder, "owner").await;
    let mut tx = w.fx.tx(w.household).await;
    let tuple: Uuid = sqlx::query_scalar(
        "SELECT id FROM core.authz_tuples WHERE object_id = $1 AND relation = 'owner' LIMIT 1",
    )
    .bind(w.folder.id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let any = if_match("*").await;
    let api = w.api.get().unwrap();

    let id = ObjectRef::new("core/share", tuple).to_string();
    let problem = update(&w.ctx, api, &w.owner, &id, &any, &role("viewer"))
        .await
        .unwrap_err();

    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());
}

#[tokio::test]
async fn a_module_turned_off_takes_no_change() {
    let w = World::new().await;
    w.fx.turn_off(w.household, "files").await;

    let problem = w.change(&w.share, &role("editor")).await.unwrap_err();

    assert_eq!(code(&problem), CoreProblem::NotFound.type_uri());
}
