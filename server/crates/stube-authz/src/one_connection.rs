//! A request must not wait for a second connection while it holds one: with every
//! connection held by such a request, none of them could go on.

use std::sync::Arc;

use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_sdk::authz::ObjectRef;
use stube_sdk::mcp::ToolReplay;
use stube_sdk::principal::{ClientId, Jti, PrincipalKind, Role, Scopes};
use stube_sdk::{GlobalId, ModuleCtx, Principal};

use crate::http::{Api, ApiHandle};
use crate::links::{self, LinkQuery, LinkRequest};
use crate::shares::tests::{Catalog, account, engine, folder, grant, request};
use crate::shares::{self, Audience, DirectGrant, ShareQuery, ShareRequest, leave};
use crate::test_support::{Fixture, context, context_over};

/// A household with an owner's folder, shared with `bob` and with all members, and a
/// link to it, on a pool of one connection.
struct World {
    fx: Fixture,
    owner: Principal,
    bob: Principal,
    object: ObjectRef,
    api: ApiHandle,
    with_bob: String,
    with_members: String,
    link: String,
}

impl World {
    async fn new() -> Self {
        let fx = Fixture::with_max_connections(1).await;
        let home = fx.household("Home").await;
        let owner = fx.member(home, "owner").await;
        let bob = fx.member(home, "member").await;
        let object = folder();
        grant(&fx, home, &owner, &owner, &object, "owner").await;
        let api = ApiHandle::default();
        api.set(
            Api::new(engine())
                .with_objects(Arc::new(Catalog::knowing(&[&object])))
                .with_public_url("https://stube.test".to_owned()),
        );
        let ctx = context(&fx, &[]);
        let share = async |request: ShareRequest| {
            shares::create(&ctx, api.get().unwrap(), &owner, &request)
                .await
                .unwrap()
                .id
        };
        let with_bob = share(request(&object, &account(&bob), "viewer")).await;
        let members = ObjectRef::new("core/household", home.uuid()).to_string();
        let with_members = share(ShareRequest {
            audience: Some(Audience::Members),
            ..request(&object, &members, "viewer")
        })
        .await;
        let link = LinkRequest {
            object: object.to_string(),
            role: "viewer".to_owned(),
            expires_at: None,
            password: None,
        };
        let link = links::create(&ctx, api.get().unwrap(), &owner, &link)
            .await
            .unwrap()
            .id;
        Self {
            fx,
            owner,
            bob,
            object,
            api,
            with_bob,
            with_members,
            link,
        }
    }

    /// A context that has yet to read the household's module choices, as the server
    /// does again every few seconds.
    fn cold(&self) -> ModuleCtx {
        let files = ModuleAvailability {
            id: "files".to_owned(),
            default_enabled: true,
            instance_enabled: true,
        };
        let modules = HouseholdModulesStore::new(self.fx.db().clone(), [files]);
        context_over(&self.fx, Arc::new(modules))
    }

    /// The owner acting through a client they approved to call `tool`. The approvals
    /// table is `stube-mcp`'s, which this crate does not depend on: only the columns
    /// read here are made.
    async fn agent_with_approval(&self, tool: &str) -> Principal {
        let agent = Principal::mint(
            PrincipalKind::User,
            Jti::new("agent"),
            ["core:write", "files:write"]
                .into_iter()
                .collect::<Scopes>(),
        )
        .with_account_id(self.owner.account_id().unwrap())
        .with_household_id(self.owner.household_id().unwrap())
        .with_membership_role(Role::Owner)
        .with_client_id(ClientId::new("assistant"));
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "CREATE TABLE core.mcp_approvals (household_id uuid, account_id uuid, \
             client_id text, scopes text[], tool_snapshot text[], revoked_at timestamptz)",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.mcp_approvals \
             VALUES ($1, $2, 'assistant', '{core:write,files:write}', ARRAY[$3], NULL)",
        )
        .bind(self.owner.household_id().unwrap())
        .bind(self.owner.account_id().unwrap().uuid())
        .bind(tool)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        agent
    }

    async fn list_shares(&self, query: ShareQuery) -> usize {
        shares::list(&self.cold(), self.api.get().unwrap(), &self.owner, &query)
            .await
            .unwrap()
            .items
            .len()
    }

    async fn list_links(&self, query: LinkQuery) -> usize {
        links::list(&self.cold(), self.api.get().unwrap(), &self.owner, &query)
            .await
            .unwrap()
            .items
            .len()
    }
}

#[tokio::test]
async fn the_shares_of_an_object_are_listed() {
    let w = World::new().await;
    let query = ShareQuery {
        object: Some(w.object.to_string()),
        ..ShareQuery::default()
    };

    assert_eq!(w.list_shares(query).await, 2);
}

#[tokio::test]
async fn the_shares_of_several_objects_are_listed() {
    let w = World::new().await;
    let query = ShareQuery {
        objects: Some(w.object.to_string()),
        ..ShareQuery::default()
    };

    assert_eq!(w.list_shares(query).await, 2);
}

#[tokio::test]
async fn the_shares_naming_the_caller_are_listed() {
    let w = World::new().await;
    let query = ShareQuery {
        subject: Some("me".to_owned()),
        ..ShareQuery::default()
    };

    shares::list(&w.cold(), w.api.get().unwrap(), &w.bob, &query)
        .await
        .unwrap();
}

/// `core_unshare`, confirmed by a person: the one revocation that reads the module
/// choices.
#[tokio::test]
async fn a_confirmed_revocation_of_a_share_is_replayed() {
    let w = World::new().await;
    let agent = w.agent_with_approval("core_unshare").await;
    let grant: DirectGrant = serde_json::from_value(serde_json::json!({
        "id": w.with_bob,
        "object": GlobalId::try_from(&w.object).unwrap(),
        "subject": account(&w.bob),
        "role": "viewer",
        "etag": "not read by a replay",
    }))
    .unwrap();
    let stored = ToolReplay::Stored(serde_json::json!({ "stored": true }));

    let answer = shares::revoke_grant(
        &w.cold(),
        w.api.get().unwrap(),
        &agent,
        &w.with_bob,
        Some((&grant, &stored)),
    )
    .await
    .unwrap();

    assert_eq!(answer, serde_json::json!({ "stored": true }));
}

#[tokio::test]
async fn a_household_share_is_left() {
    let w = World::new().await;

    leave(&w.cold(), w.api.get().unwrap(), &w.bob, &w.with_members)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_links_of_an_object_are_listed() {
    let w = World::new().await;
    let query = LinkQuery {
        object: Some(w.object.to_string()),
        ..LinkQuery::default()
    };

    assert_eq!(w.list_links(query).await, 1);
}

#[tokio::test]
async fn the_links_of_several_objects_are_listed() {
    let w = World::new().await;
    let query = LinkQuery {
        objects: Some(w.object.to_string()),
        ..LinkQuery::default()
    };

    assert_eq!(w.list_links(query).await, 1);
}

#[tokio::test]
async fn a_link_is_revoked() {
    let w = World::new().await;

    links::revoke(&w.cold(), w.api.get().unwrap(), &w.owner, &w.link)
        .await
        .unwrap();
}
