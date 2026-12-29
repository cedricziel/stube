//! `GET /admin/households` (the `manage-mounts` spec, "A server admin sees the households by
//! name"): what a server admin chooses from, for example who may use a mounted folder.
//!
//! Names only, and no MCP tool: `/mcp` tokens never carry `instance:admin`.

use axum::routing::get;
use axum::{Extension, Json};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_db::households::Households;
use stube_sdk::{HouseholdId, Principal, Problem};

use super::{ApiHandle, Route, internal};

pub(super) fn routes() -> Vec<Route> {
    vec![(Method::GET, "/households", "listHouseholds", get(list))]
}

#[derive(Serialize)]
struct HouseholdBody {
    id: HouseholdId,
    name: String,
}

async fn list(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    services.instance_admin(&principal).await?;
    let items: Vec<HouseholdBody> = Households::new(services.db.clone())
        .list_active()
        .await
        .map_err(internal)?
        .into_iter()
        .map(|household| HouseholdBody {
            id: household.id,
            name: household.name,
        })
        .collect();
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}
