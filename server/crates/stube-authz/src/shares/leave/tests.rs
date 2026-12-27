use std::sync::Arc;

use stube_sdk::authz::ObjectRef;
use stube_sdk::{CoreProblem, HouseholdId, ModuleCtx, Principal, Problem};

use super::leave;
use crate::http::ApiHandle;
use crate::shares::tests::{
    Catalog, account, engine, folder, grant, handle, if_match, owner, request,
};
use crate::shares::{
    Audience, ShareItem, ShareQuery, ShareRequest, ShareUpdate, create, list, revoke, update,
};
use crate::test_support::{Fixture, context, link_principal};

/// A share request, for members only when the subject is the household.
fn shared(object: &ObjectRef, subject: &str, role: &str) -> ShareRequest {
    let mut request = request(object, subject, role);
    request.audience = subject
        .starts_with("stube:core:household:")
        .then_some(Audience::Members);
    request
}

struct World {
    fx: Fixture,
    ctx: ModuleCtx,
    api: ApiHandle,
    h: HouseholdId,
    folder: ObjectRef,
    owner: Principal,
    bob: Principal,
    carol: Principal,
}

fn household(h: HouseholdId) -> String {
    ObjectRef::new("core/household", h.uuid()).to_string()
}

/// What one member can see: the check, the batch check, the object list, who can view and
/// the shares naming them.
#[derive(Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "one flag per way of reading")]
struct Sight {
    view: bool,
    batch: bool,
    listed: bool,
    subject: bool,
    shares: usize,
}

const NOTHING: Sight = Sight {
    view: false,
    batch: false,
    listed: false,
    subject: false,
    shares: 0,
};

impl World {
    async fn new() -> Self {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let folder = folder();
        let owner = owner(&fx, h, &folder).await;
        let bob = fx.member(h, "member").await;
        let carol = fx.member(h, "member").await;
        let ctx = context(&fx, &[]);
        let api = handle(engine(), Catalog::knowing(&[&folder]));
        Self {
            fx,
            ctx,
            api,
            h,
            folder,
            owner,
            bob,
            carol,
        }
    }

    fn api(&self) -> &crate::http::Api {
        self.api.get().unwrap()
    }

    async fn share(&self, subject: &str, role: &str) -> ShareItem {
        let request = shared(&self.folder, subject, role);
        create(&self.ctx, self.api(), &self.owner, &request)
            .await
            .unwrap()
    }

    async fn everyone(&self, role: &str) -> ShareItem {
        self.share(&household(self.h), role).await
    }

    async fn leave(&self, who: &Principal, share: &ShareItem) -> Result<(), Problem> {
        leave(&self.ctx, self.api(), who, &share.id).await
    }

    async fn sight(&self, who: &Principal) -> Sight {
        let engine = engine();
        let account = who.account_id().unwrap();
        let mut tx = self.fx.tx(self.h).await;
        let view = engine
            .check(&mut tx, who, "view", &self.folder)
            .await
            .unwrap();
        let batch = engine
            .check_batch_as(&mut tx, account, "view", std::slice::from_ref(&self.folder))
            .await
            .unwrap()[0];
        let listed = engine
            .list_objects(&mut tx, who, "view", "files/folder", None, 50)
            .await
            .unwrap();
        let listed = format!("{listed:?}").contains(&self.folder.id.to_string());
        let subject = engine
            .list_subjects(&mut tx, &self.folder, "view")
            .await
            .unwrap()
            .iter()
            .any(|one| one.id == account.uuid());
        tx.rollback().await.unwrap();
        let query = ShareQuery {
            subject: Some("me".to_owned()),
            ..ShareQuery::default()
        };
        let shares = list(&self.ctx, self.api(), who, &query)
            .await
            .unwrap()
            .items
            .len();
        Sight {
            view,
            batch,
            listed,
            subject,
            shares,
        }
    }

    async fn declines(&self) -> i64 {
        let mut tx = self.fx.tx(self.h).await;
        let count = sqlx::query_scalar("SELECT count(*) FROM core.share_declines")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        count
    }

    async fn epoch(&self) -> u64 {
        let mut tx = self.fx.tx(self.h).await;
        let epoch = crate::write::acl_epoch(&mut tx, engine().schema())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        epoch
    }
}

#[tokio::test]
async fn share_leave_takes_the_object_from_the_caller_alone() {
    let w = World::new().await;
    let share = w.everyone("viewer").await;
    let (bob, carol, owner) = (
        w.sight(&w.bob).await,
        w.sight(&w.carol).await,
        w.sight(&w.owner).await,
    );
    assert!(
        bob.view && bob.listed && bob.subject && bob.shares == 1,
        "{bob:?}"
    );
    let epoch = w.epoch().await;

    w.leave(&w.bob, &share).await.unwrap();
    w.leave(&w.bob, &share).await.unwrap();

    assert_eq!(w.sight(&w.bob).await, NOTHING);
    assert_eq!(w.sight(&w.carol).await, carol);
    assert_eq!(w.sight(&w.owner).await, owner);
    assert!(w.epoch().await > epoch);
    let joined = w.fx.member(w.h, "member").await;
    assert_eq!(w.sight(&joined).await, carol);
}

#[tokio::test]
async fn share_leave_keeps_what_another_grant_gives() {
    let w = World::new().await;
    let share = w.everyone("viewer").await;
    let named = w.share(&account(&w.bob), "editor").await;

    w.leave(&w.bob, &share).await.unwrap();
    assert!(w.sight(&w.bob).await.view);

    revoke(&w.ctx, w.api(), &w.bob, &named.id).await.unwrap();
    assert_eq!(w.sight(&w.bob).await, NOTHING);

    w.share(&account(&w.bob), "viewer").await;
    assert!(w.sight(&w.bob).await.view);
}

#[tokio::test]
async fn share_leave_survives_a_role_change_and_not_a_new_share() {
    let w = World::new().await;
    let share = w.everyone("viewer").await;
    w.leave(&w.bob, &share).await.unwrap();

    let change = ShareUpdate {
        role: Some("editor".to_owned()),
        ..ShareUpdate::default()
    };
    let version = if_match(&share.etag).await;
    update(&w.ctx, w.api(), &w.owner, &share.id, &version, &change)
        .await
        .unwrap();
    assert_eq!(w.sight(&w.bob).await, NOTHING);

    // Making the share again with another role replaces the row under the same id.
    w.everyone("viewer").await;
    assert_eq!(w.sight(&w.bob).await, NOTHING);

    revoke(&w.ctx, w.api(), &w.owner, &share.id).await.unwrap();
    w.everyone("viewer").await;
    assert!(w.sight(&w.bob).await.view);
}

#[tokio::test]
async fn share_leave_is_forgotten_with_the_membership() {
    let w = World::new().await;
    let share = w.everyone("viewer").await;
    w.leave(&w.bob, &share).await.unwrap();
    let account = w.bob.account_id().unwrap().uuid();

    let mut tx = w.fx.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
        .bind(w.h)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(w.h)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert!(w.sight(&w.bob).await.view);
}

#[tokio::test]
async fn share_leave_refuses_what_is_not_the_callers_to_leave() {
    let w = World::new().await;
    let guest = w.fx.member(w.h, "guest").await;
    let elsewhere = w.fx.household("Other").await;
    let stranger = w.fx.member(elsewhere, "member").await;
    let share = w.everyone("viewer").await;
    let named = w.share(&account(&w.carol), "viewer").await;
    let not_found = CoreProblem::NotFound.type_uri();
    let invalid = CoreProblem::Validation.type_uri();
    let forbidden = CoreProblem::Forbidden.type_uri();

    for (who, share, problem) in [
        (&guest, &share, not_found),
        (&stranger, &share, not_found),
        (&w.bob, &named, not_found),
        (&w.carol, &named, invalid),
        (&w.owner, &share, invalid),
        (&link_principal(w.h), &share, forbidden),
    ] {
        let got = w.leave(who, share).await.unwrap_err();
        assert_eq!(got.type_uri(), problem);
    }
    assert_eq!(w.declines().await, 0);
    assert!(w.sight(&w.owner).await.view);
}

#[tokio::test]
async fn share_leave_refuses_a_type_that_does_not_allow_it() {
    let w = World::new().await;
    let shelf = ObjectRef::new("files/shelf", uuid::Uuid::now_v7());
    grant(&w.fx, w.h, &w.owner, &w.owner, &shelf, "owner").await;
    let api = handle(Arc::clone(&engine()), Catalog::knowing(&[&shelf]));
    let share = create(
        &w.ctx,
        api.get().unwrap(),
        &w.owner,
        &shared(&shelf, &household(w.h), "viewer"),
    )
    .await
    .unwrap();

    let got = leave(&w.ctx, api.get().unwrap(), &w.bob, &share.id)
        .await
        .unwrap_err();

    assert_eq!(got.type_uri(), CoreProblem::Validation.type_uri());
}

#[tokio::test]
async fn share_leave_never_shows_in_another_household() {
    let w = World::new().await;
    let elsewhere = w.fx.household("Other").await;
    let share = w.everyone("viewer").await;
    w.leave(&w.bob, &share).await.unwrap();

    let mut tx = w.fx.tx(elsewhere).await;
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM core.share_declines")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();

    assert_eq!(seen, 0);
    assert_eq!(w.declines().await, 1);
}
