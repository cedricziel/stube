//! `ParityExemption` for POST contact. Only a user client can report its own
//! pairing or acknowledge detach. Agents must never attest to either event.
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::post,
};
use http::Method;
use serde::Deserialize;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, Required, Response as ApiResponse,
    path::{OperationBuilder, Parameter, ParameterIn},
    request_body::RequestBody,
};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::route::{AuthMethods, IdempotencyMode};
use stube_sdk::{
    CoreProblem, GlobalId, IdempotencyCompletion, ModuleCtx, Problem, RouteMeta, RouteSpec,
    StoredResponse, TxScope,
};
use uuid::Uuid;

const CONTACT: &str = "/folders/{id}/sync-pairings/{pairing}/contact";

#[derive(Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum SyncPairingContact {
    Register {
        /// Immutable preset. One of home, work, travel, shared or other.
        #[schema(pattern = "^(home|work|travel|shared|other)$")]
        label: String,
    },
    Check {},
    Stopped {},
}

async fn contact(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((folder, pairing)): Path<(Uuid, Uuid)>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&p)?).await?;
    let owner = crate::sync_report::authorize(&ctx, &mut tx, &p, folder, true).await?;
    let invalid = || Problem::core(CoreProblem::Validation);
    GlobalId::from_parts("files", "pairing", pairing).map_err(|_| invalid())?;
    if let Some(Extension(stored)) = replay {
        tx.commit().await?;
        return crate::nodes::original(stored);
    }
    let observation: SyncPairingContact = serde_json::from_slice(&body).map_err(|_| invalid())?;
    let household = tx.household().uuid();
    match observation {
        SyncPairingContact::Register { label } => {
            if !matches!(
                label.as_str(),
                "home" | "work" | "travel" | "shared" | "other"
            ) {
                return Err(invalid());
            }
            sqlx::query(
                "INSERT INTO m_files.sync_pairings(household_id,folder_id,account_id,pairing_id,label)
                 VALUES($1,$2,$3,$4,$5) ON CONFLICT(household_id,folder_id,account_id,pairing_id)
                 DO UPDATE SET received_at=clock_timestamp()",
            )
            .bind(household)
            .bind(folder)
            .bind(owner)
            .bind(pairing)
            .bind(label)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        }
        SyncPairingContact::Check {} | SyncPairingContact::Stopped {} => {
            let result = sqlx::query(
                "UPDATE m_files.sync_pairings SET received_at=clock_timestamp(),
                 state=CASE WHEN $5 THEN 'stopped' ELSE state END
                 WHERE household_id=$1 AND folder_id=$2 AND account_id=$3 AND pairing_id=$4",
            )
            .bind(household)
            .bind(folder)
            .bind(owner)
            .bind(pairing)
            .bind(matches!(observation, SyncPairingContact::Stopped {}))
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if result.rows_affected() == 0 {
                return Err(Problem::core(CoreProblem::NotFound));
            }
        }
    }
    crate::sync_report::finish_observation(tx, completion).await
}

pub(crate) fn contact_route() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("SyncPairingContact".into(), SyncPairingContact::schema());
    let pairing = Parameter::builder()
        .name("pairing")
        .parameter_in(ParameterIn::Path)
        .description(Some("The pairing's UUIDv7"))
        .required(Required::True)
        .schema(Some(String::schema()))
        .build();
    let op = OperationBuilder::new()
        .operation_id(Some("contactSyncPairing"))
        .tag("files")
        .parameter(pairing)
        .request_body(Some(
            RequestBody::builder()
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(Ref::from_schema_name("SyncPairingContact"))),
                )
                .build(),
        ))
        .response(
            "204",
            ApiResponse::new("Observation recorded. Check current state before transfer."),
        )
        .response(
            "400",
            crate::scan::problem_response("Invalid pairing or observation"),
        )
        .response(
            "404",
            crate::scan::problem_response("No editable Home folder or unknown pairing"),
        )
        .build();
    RouteSpec::new(1, Method::POST, CONTACT, post(contact), op)
        .with_components(components)
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_auth(AuthMethods::Bearer)
                .with_body_limit(256)
                .with_idempotency(IdempotencyMode::ReplayAuthorized),
        )
}
