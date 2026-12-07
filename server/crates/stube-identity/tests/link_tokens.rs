//! Share-link tokens (identity task 25.1): `LinkTokenIssuer` signs `kind=link`
//! tokens, the `/api` verifier accepts them through `LinkLookup`, and `/mcp`
//! rejects them.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::{Arc, Mutex};

use common::Fixture;
use common::oauth::ISSUER;
use http::StatusCode;
use stube_identity::tokens::verify::{Resource, TokenVerifiers};
use stube_sdk::principal::PrincipalKind;
use stube_sdk::{
    BoxFuture, GlobalId, HouseholdId, LinkLookup, LinkState, LinkTokenIssuer, Problem, Scopes,
};
use uuid::Uuid;

/// A link lookup whose single state the test can change.
#[derive(Clone, Default)]
struct FakeLinks(Arc<Mutex<Option<LinkState>>>);

impl FakeLinks {
    fn live(household: HouseholdId) -> Self {
        Self(Arc::new(Mutex::new(Some(LinkState::new(
            household,
            false,
            None,
            ["files:read"].into_iter().collect(),
        )))))
    }

    fn revoke(&self) {
        let mut state = self.0.lock().unwrap();
        if let Some(state) = state.as_mut() {
            state.revoked = true;
        }
    }
}

impl LinkLookup for FakeLinks {
    fn lookup<'a>(&'a self, _: &'a GlobalId) -> BoxFuture<'a, Result<Option<LinkState>, Problem>> {
        Box::pin(async move { Ok(self.0.lock().unwrap().clone()) })
    }
}

async fn verifiers(fx: &Fixture, links: FakeLinks) -> TokenVerifiers {
    let keys = fx.signing_keys();
    keys.rotate().await.unwrap();
    let clock: Arc<dyn stube_identity::clock::Clock> = fx.clock.clone();
    let verifiers = TokenVerifiers::new(fx.db().clone(), keys, &ISSUER.parse().unwrap(), clock);
    verifiers.attach_link_lookup(Arc::new(links));
    verifiers
}

fn link() -> GlobalId {
    GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap()
}

#[tokio::test]
async fn issued_token_verifies_as_link_principal() {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let links = FakeLinks::live(household);
    let verifiers = verifiers(&fx, links).await;
    let link_id = link();
    let scopes: Scopes = ["files:read"].into_iter().collect();

    let issued = verifiers.issue(household, &link_id, &scopes).await.unwrap();
    let principal = verifiers
        .verifier(Resource::Api)
        .verify(&issued.access_token)
        .await
        .unwrap();

    assert_eq!(principal.kind(), PrincipalKind::Link);
    assert_eq!(principal.link_id(), Some(&link_id));
    assert_eq!(principal.household_id(), Some(household));
    assert!(principal.account_id().is_none());
    assert_eq!(
        principal.scopes().iter().collect::<Vec<_>>(),
        ["files:read"]
    );
}

#[tokio::test]
async fn revoked_link_token_is_401() {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let links = FakeLinks::live(household);
    let verifiers = verifiers(&fx, links.clone()).await;
    let issued = verifiers
        .issue(household, &link(), &["files:read"].into_iter().collect())
        .await
        .unwrap();

    links.revoke();
    let problem = verifiers
        .verifier(Resource::Api)
        .verify(&issued.access_token)
        .await
        .unwrap_err();

    assert_eq!(problem.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(problem.type_uri(), "urn:stube:problem:unauthenticated");
}

#[tokio::test]
async fn link_token_rejected_at_mcp() {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let verifiers = verifiers(&fx, FakeLinks::live(household)).await;
    let issued = verifiers
        .issue(household, &link(), &["files:read"].into_iter().collect())
        .await
        .unwrap();

    let problem = verifiers
        .verifier(Resource::Mcp)
        .verify(&issued.access_token)
        .await
        .unwrap_err();

    assert_eq!(problem.status(), StatusCode::UNAUTHORIZED);
}
