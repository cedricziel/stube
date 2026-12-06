//! End-to-end paging through the gateway: a test module's list handler pages with
//! `ctx.cursors()`, as module handlers do.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::routing::get;
use http::{Method, StatusCode};
use sha2::{Digest, Sha256};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::{ModuleCtx, Page, PageRequest, Problem, Role, RouteSpec};

use super::SealedCursors;
use crate::testing::{
    FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, ctx_builder, sealer, send,
    user,
};
use crate::{RouteTable, Verifiers, with_error_rendering};

const OP: &str = "files.list_items";
const ITEMS: u64 = 120;

/// What `principal` may see: guests do not see multiples of 7.
fn visible(principal: &HouseholdPrincipal, item: u64) -> bool {
    principal.membership_role() != Some(Role::Guest) || item % 7 != 0
}

/// Items 1 to 120 in order; the keyset is the last item returned.
async fn list_items(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(page): Query<PageRequest>,
) -> Result<Json<Page<u64>>, Problem> {
    let cursors = ctx.cursors()?;
    // No query parameters besides `cursor` and `limit`.
    let query_fp: [u8; 32] = Sha256::digest(b"").into();
    let after = match &page.cursor {
        Some(cursor) => cursors
            .open(&principal, OP, query_fp, cursor)?
            .as_u64()
            .unwrap_or_default(),
        None => 0,
    };
    let limit = usize::try_from(page.limit()).unwrap_or(usize::MAX);
    let mut items: Vec<u64> = (after + 1..=ITEMS)
        .filter(|&item| visible(&principal, item))
        .take(limit + 1)
        .collect();
    let next_cursor = if items.len() > limit {
        items.truncate(limit);
        let last = items.last().copied().unwrap_or_default();
        Some(cursors.seal(&principal, OP, query_fp, &last.into())?)
    } else {
        None
    };
    Ok(Json(Page { items, next_cursor }))
}

fn app() -> axum::Router {
    let household = stube_sdk::HouseholdId::new();
    let member = |jti: &str, role| {
        user(jti, &["files:read"])
            .with_household_id(household)
            .with_membership_role(role)
    };
    let verifiers = Verifiers::builder()
        .token(Arc::new(
            FakeVerifier::default()
                .accept("alice", member("alice", Role::Member))
                .accept("guest", member("guest", Role::Guest)),
        ))
        .app_password(Arc::new(FakeAppPasswordVerifier::default()))
        .build()
        .unwrap();
    let module = TestModule::new("files", |c| {
        c.add(RouteSpec::new(
            1,
            Method::GET,
            "/items",
            get(list_items),
            Operation::new(),
        ));
    });
    let cursors = Arc::new(SealedCursors::new(sealer()));
    let ctx = move |module: &'static str| {
        ctx_builder(&stube_sdk::Manifest::new(module, "0.1.0").contract("^1"))
            .cursors(cursors.clone())
            .build()
            .unwrap()
    };
    with_error_rendering(
        RouteTable::build(&contributions(vec![module]).unwrap())
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &crate::testing::binding(),
                &crate::testing::rate_limits(),
                &crate::testing::idempotency(),
            ),
    )
}

/// Follows `next_cursor` from the first page; returns every page's items.
async fn walk(app: &axum::Router, token: &str, limit: u32) -> Vec<Vec<u64>> {
    let auth = format!("Bearer {token}");
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut path = format!("/api/files/v1/items?limit={limit}");
        if let Some(cursor) = &cursor {
            path.push_str(&format!("&cursor={cursor}"));
        }
        let (status, _, body) = send(app.clone(), "GET", &path, &[("authorization", &auth)]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let page: serde_json::Value = serde_json::from_str(&body).unwrap();
        pages.push(serde_json::from_value(page["items"].clone()).unwrap());
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => return pages,
        }
        assert!(pages.len() <= 10, "paging does not end");
    }
}

#[tokio::test]
async fn walk_120_items_in_pages_of_50() {
    let pages = walk(&app(), "alice", 50).await;

    let sizes: Vec<usize> = pages.iter().map(Vec::len).collect();
    assert_eq!(sizes, [50, 50, 20]);
    let items: Vec<u64> = pages.concat();
    assert_eq!(items, (1..=ITEMS).collect::<Vec<_>>());
}

#[tokio::test]
async fn invisible_items_never_appear_in_pages() {
    let app = app();
    let pages = walk(&app, "guest", 50).await;

    let items: Vec<u64> = pages.concat();
    let expected: Vec<u64> = (1..=ITEMS).filter(|item| item % 7 != 0).collect();
    assert_eq!(items, expected, "full pages of visible items, in order");
    assert_eq!(pages[0].len(), 50);

    // A cursor of alice's is no way into the guest's view.
    let (_, _, first) = send(
        app.clone(),
        "GET",
        "/api/files/v1/items?limit=50",
        &[("authorization", "Bearer alice")],
    )
    .await;
    let cursor = serde_json::from_str::<serde_json::Value>(&first).unwrap()["next_cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, _, body) = send(
        app,
        "GET",
        &format!("/api/files/v1/items?cursor={cursor}"),
        &[("authorization", "Bearer guest")],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("urn:stube:problem:validation"), "{body}");
}
