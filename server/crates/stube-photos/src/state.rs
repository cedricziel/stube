//! Per-account `favourite` and `archived` for assets (photos design D5, task 11.2a): the
//! service `POST /assets/state` calls and that a later `photos_set_state` will call, so both
//! surfaces share one authorization path.
//!
//! The state belongs to the caller's account alone: nobody else's row is read or written. A
//! change to an asset is written to every identical asset the caller holds too, since the
//! library lists them as one. An asset takes the change only if the caller could also see it in their own timeline, which
//! is when it is live, viewable, not a Live Photo clip its viewable still withholds, and not
//! hidden by the caller. Every other id answers `not-found` without a reason.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use stube_sdk::ModuleCtx;
use stube_sdk::authz::Authz;
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::scope::TxScope;
use utoipa::ToSchema;
use uuid::Uuid;

/// The most assets one request takes.
pub(crate) const MAX_ASSETS: usize = 500;

/// The flags to set on a list of assets, for the caller's account.
#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct PhotosSetStateRequest {
    /// 1 to 500 global asset ids (`stube:photos:asset:<uuid>`); repeats count once.
    assets: Vec<String>,
    /// Whether the caller favourites the assets; left alone when absent.
    favourite: Option<bool>,
    /// Whether the caller archives the assets; left alone when absent.
    archived: Option<bool>,
}

/// What became of one id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PhotosStateStatus {
    /// The asset has the requested values now, whether or not they changed.
    Updated,
    /// The caller has no such asset to change.
    NotFound,
}

/// The answer for one asset.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosStateResult {
    /// The global asset id as asked.
    id: String,
    status: PhotosStateStatus,
}

/// The answers, one per distinct id, in the order the ids first appeared.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosSetStateResult {
    results: Vec<PhotosStateResult>,
}

pub(crate) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosSetStateRequest", PhotosSetStateRequest::schema()),
        ("PhotosSetStateResult", PhotosSetStateResult::schema()),
        ("PhotosStateResult", PhotosStateResult::schema()),
        ("PhotosStateStatus", PhotosStateStatus::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// `photos_set_state`: the same change as `POST /assets/state`, over the same service.
///
/// Not read-only, so the host requires `photos:write` of the token and hides the tool from one
/// without it (`ToolSpec::required_scopes`). The tool sets values, so repeating a call leaves
/// the same state and needs no replay storage of its own.
pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "set_state",
        "Set favourite or archived",
        "Sets the caller's own favourite and archived flags on up to 500 assets, given by \
         global id. A flag left out keeps its value. A change reaches every identical copy the \
         caller holds, since they are one photo. Each id answers `updated`, or \
         `not-found` when the asset is missing, not visible to the caller, a Live Photo clip \
         kept with its photo, or hidden by the caller. Share-link callers and callers \
         without an account are refused.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "assets": {
                "type": "array",
                "description": "Global asset ids; repeats count once.",
                "minItems": 1,
                "maxItems": MAX_ASSETS,
                "items": {"type": "string", "pattern": "^stube:photos:asset:[0-9a-f-]{36}$"},
            },
            "favourite": {"type": "boolean", "description": "Whether to favourite the assets."},
            "archived": {"type": "boolean", "description": "Whether to archive the assets."},
        },
        "required": ["assets"],
        "additionalProperties": false,
    }))
    .output_schema(output_schema())
    .annotations(ToolAnnotations::new(false, false, true, false))
    // The output holds ids the server made and a fixed status word, nothing a user or an
    // outside party wrote, so the host's own provenance applies.
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("POST", "/assets/state")
    .build()
}

/// The schema of [`PhotosSetStateResult`] as one document, its parts under `$defs`.
fn output_schema() -> serde_json::Value {
    fn local(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                if let Some(serde_json::Value::String(reference)) = map.get_mut("$ref")
                    && let Some(name) = reference.strip_prefix("#/components/schemas/")
                {
                    *reference = format!("#/$defs/{name}");
                }
                map.values_mut().for_each(local);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(local),
            _ => {}
        }
    }
    let mut root = serde_json::to_value(PhotosSetStateResult::schema()).unwrap_or_default();
    let mut defs = serde_json::to_value(components().schemas).unwrap_or_default();
    if let Some(defs) = defs.as_object_mut() {
        defs.remove("PhotosSetStateResult");
        defs.remove("PhotosSetStateRequest");
    }
    if let Some(root) = root.as_object_mut() {
        root.insert("$defs".to_owned(), defs);
    }
    local(&mut root);
    root
}

/// Serves `set_state`: the arguments are the REST body, read by the same [`parse`], and the
/// answer is the REST answer.
pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    args: serde_json::Value,
) -> Result<serde_json::Value, Problem> {
    let body = serde_json::to_vec(&args).map_err(|error| Problem::internal(&error))?;
    let request = parse(&body)?;
    let result = set_state(ctx, tool.scope(), tool.principal(), &request).await?;
    serde_json::to_value(result).map_err(|error| Problem::internal(&error))
}

/// Only members with an account have state to keep; links and accountless principals do not.
pub(crate) fn ensure_member(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link || principal.account_id().is_none() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

/// `key` as one reference token of a JSON pointer (RFC 6901): `~` first, then `/`.
pub(crate) fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Reads a request body, naming each fault by JSON pointer.
pub(crate) fn parse(body: &[u8]) -> Result<PhotosSetStateRequest, Problem> {
    let whole = |message: String| Problem::validation([FieldError::new("", message)]);
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|error| whole(error.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(whole("expected a JSON object".to_owned()));
    };
    let mut faults = Vec::new();
    for key in object.keys() {
        match key.as_str() {
            "assets" | "favourite" | "archived" => {}
            "hidden" => faults.push(FieldError::new("/hidden", "hidden is not supported yet")),
            other => faults.push(FieldError::new(
                format!("/{}", escape(other)),
                "unknown field",
            )),
        }
    }
    for flag in ["favourite", "archived"] {
        if object.get(flag).is_some_and(|value| !value.is_boolean()) {
            faults.push(FieldError::new(
                format!("/{flag}"),
                "expected true or false",
            ));
        }
    }
    match object.get("assets") {
        Some(serde_json::Value::Array(assets)) => {
            if assets.is_empty() || assets.len() > MAX_ASSETS {
                faults.push(FieldError::new(
                    "/assets",
                    format!(
                        "{} ids given; between 1 and {MAX_ASSETS} are allowed",
                        assets.len()
                    ),
                ));
            }
            for (index, asset) in assets.iter().enumerate() {
                if !asset.is_string() {
                    faults.push(FieldError::new(
                        format!("/assets/{index}"),
                        "expected a global asset id",
                    ));
                }
            }
        }
        _ => faults.push(FieldError::new(
            "/assets",
            "expected a list of global asset ids",
        )),
    }
    if faults.is_empty() && !object.contains_key("favourite") && !object.contains_key("archived") {
        faults.push(FieldError::new("", "give favourite, archived or both"));
    }
    if !faults.is_empty() {
        return Err(Problem::validation(faults));
    }
    serde_json::from_value(value).map_err(|error| whole(error.to_string()))
}

/// The distinct asset uuids of `request`, in first-appearance order.
fn distinct(request: &PhotosSetStateRequest) -> Result<Vec<Uuid>, Problem> {
    let mut seen = BTreeSet::new();
    let mut ordered = Vec::new();
    let mut faults = Vec::new();
    for (index, id) in request.assets.iter().enumerate() {
        match id.parse::<stube_sdk::GlobalId>() {
            Ok(global) if global.module() == "photos" && global.type_name() == "asset" => {
                if seen.insert(global.uuid()) {
                    ordered.push(global.uuid());
                }
            }
            _ => faults.push(FieldError::new(
                format!("/assets/{index}"),
                "not a global asset id: expected stube:photos:asset:<uuid>",
            )),
        }
    }
    if faults.is_empty() {
        Ok(ordered)
    } else {
        Err(Problem::validation(faults))
    }
}

/// Sets the flags of `request` on the assets of the caller's account that the caller may change.
pub(crate) async fn set_state(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    request: &PhotosSetStateRequest,
) -> Result<PhotosSetStateResult, Problem> {
    ensure_member(principal)?;
    let ids = distinct(request)?;
    let account = principal
        .account_id()
        .map(|account| account.uuid())
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(scope).await?;
    let live: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT a.id, a.motion_of FROM m_photos.assets a \
         WHERE a.household_id = core.current_household() AND a.id = ANY($1) \
           AND a.trashed_at IS NULL",
    )
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    // What the caller may view, among the assets asked about and the stills of their clips.
    let wanted: Vec<Uuid> = live
        .iter()
        .flat_map(|(id, still)| std::iter::once(*id).chain(*still))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut viewable: Vec<Uuid> = Vec::new();
    for chunk in wanted.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|id| ObjectRef::new("photos/asset", *id))
            .collect();
        let views = authz
            .check_batch(&mut tx, principal, "view", &objects)
            .await?;
        viewable.extend(
            chunk
                .iter()
                .zip(views)
                .filter(|(_, view)| *view)
                .map(|(id, _)| *id),
        );
    }
    let through_album = seen_through_album(&mut tx, authz, principal, &viewable).await?;
    viewable.retain(|id| !through_album.contains(id));
    let candidates: Vec<Uuid> = live.iter().map(|(id, _)| *id).collect();
    let changeable: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT a.id FROM m_photos.assets a \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $3 \
         WHERE a.household_id = core.current_household() AND a.id = ANY($2::uuid[]) \
           AND a.id = ANY($1::uuid[]) AND a.trashed_at IS NULL \
           AND NOT COALESCE(s.hidden, false) AND ",
        crate::timeline::not_a_withheld_clip!(),
    ))
    .bind(&viewable)
    .bind(&candidates)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let written: Vec<Uuid> = crate::copies::copies_of(&mut tx, authz, principal, &changeable)
        .await?
        .into_values()
        .flatten()
        .collect();
    write(&mut tx, account, &written, request).await?;
    tx.commit().await?;
    let changed: BTreeSet<Uuid> = changeable.into_iter().collect();
    let results = ids
        .into_iter()
        .map(|id| {
            let global = stube_sdk::GlobalId::from_parts("photos", "asset", id)
                .map_err(|error| Problem::internal(&error))?;
            Ok(PhotosStateResult {
                id: global.to_string(),
                status: if changed.contains(&id) {
                    PhotosStateStatus::Updated
                } else {
                    PhotosStateStatus::NotFound
                },
            })
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    Ok(PhotosSetStateResult { results })
}

/// Of the photos the caller views, those an album grant may be all that shows them. A shared
/// album is for looking, so its viewer sets no flags.
async fn seen_through_album(
    tx: &mut stube_sdk::scope::HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    viewable: &[Uuid],
) -> Result<BTreeSet<Uuid>, Problem> {
    let granted: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT asset_id FROM m_photos.album_grants WHERE asset_id = ANY($1)",
    )
    .bind(viewable)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut through = BTreeSet::new();
    for chunk in granted.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|id| ObjectRef::new("photos/asset", *id))
            .collect();
        let library = authz
            .check_batch(tx, principal, "library", &objects)
            .await?;
        through.extend(
            chunk
                .iter()
                .zip(library)
                .filter(|(_, library)| !library)
                .map(|(id, _)| *id),
        );
    }
    Ok(through)
}

/// Writes the flags on the caller's rows in one atomic upsert per asset; the version moves, and
/// with it the revisions the timeline etags use, only for rows whose values change.
///
/// A flag left out of the request keeps its stored value. A request that turns nothing on
/// creates no row, since a missing row already means every flag is off. The one race left is
/// such an all-off request against a first write that turns a flag on: the result then matches
/// one of the two serial orders and no flag a request set is lost. The ids are sorted, and
/// inserted in that order, so concurrent batches take row locks in one order and cannot
/// deadlock.
async fn write(
    tx: &mut stube_sdk::scope::HouseholdTx,
    account: Uuid,
    assets: &[Uuid],
    request: &PhotosSetStateRequest,
) -> Result<(), Problem> {
    let ordered: Vec<Uuid> = assets
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ordered.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state AS s \
           (household_id, asset_id, account_id, favourite, archived) \
         SELECT core.current_household(), t.id, $1, COALESCE($3, false), COALESCE($4, false) \
         FROM unnest($2::uuid[]) AS t(id) \
         WHERE COALESCE($3, false) OR COALESCE($4, false) \
            OR EXISTS (SELECT 1 FROM m_photos.asset_account_state e \
                 WHERE e.household_id = core.current_household() AND e.asset_id = t.id \
                   AND e.account_id = $1) \
         ORDER BY t.id \
         ON CONFLICT (household_id, asset_id, account_id) DO UPDATE \
         SET favourite = COALESCE($3, s.favourite), archived = COALESCE($4, s.archived), \
             version = s.version + 1, updated_at = now() \
         WHERE ($3::boolean IS NOT NULL AND s.favourite IS DISTINCT FROM $3) \
            OR ($4::boolean IS NOT NULL AND s.archived IS DISTINCT FROM $4)",
    )
    .bind(account)
    .bind(&ordered)
    .bind(request.favourite)
    .bind(request.archived)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::{Jti, PrincipalKind};
    use stube_sdk::{HouseholdId, Principal};
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::http::tests::{
        account, asset, context_with, gateway_app, gateway_app_idempotent, get_with_auth,
        live_photo,
    };
    use crate::test_support::{begin, engine, household, member, migrated};

    type Reply = (http::StatusCode, http::HeaderMap, serde_json::Value);

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    async fn post_with(app: &axum::Router, body: &str, key: Option<&str>) -> Reply {
        let mut request = http::Request::builder()
            .method(http::Method::POST)
            .uri("/api/photos/v1/assets/state")
            .header(http::header::CONTENT_TYPE, "application/json")
            .header(http::header::AUTHORIZATION, "Bearer timeline-test");
        if let Some(key) = key {
            request = request.header("idempotency-key", format!("\"{key}\""));
        }
        let response = app
            .clone()
            .oneshot(
                request
                    .body(axum::body::Body::from(body.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, headers, value)
    }

    async fn post(app: &axum::Router, body: serde_json::Value) -> Reply {
        post_with(app, &body.to_string(), None).await
    }

    /// The asset ids in July's bucket of `view` for the app's caller.
    async fn ids(app: &axum::Router, view: &str) -> Vec<String> {
        let (status, _, body) = get_with_auth(
            app,
            &format!("/api/photos/v1/timeline/buckets/2026-07?view={view}"),
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{view}: {body}");
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The etag of the bucket list of `view` for the app's caller.
    async fn etag(app: &axum::Router, view: &str) -> String {
        let (status, headers, body) = get_with_auth(
            app,
            &format!("/api/photos/v1/timeline/buckets?view={view}"),
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{view}: {body}");
        headers[http::header::ETAG].to_str().unwrap().to_owned()
    }

    /// `(favourite, archived, hidden, version)` of the caller's row for `id`, if any.
    async fn row(
        db: &stube_db::Db,
        home: HouseholdId,
        who: &Principal,
        id: Uuid,
    ) -> Option<(bool, bool, bool, i64)> {
        let mut tx = begin(db, home).await;
        let found = sqlx::query_as(
            "SELECT favourite, archived, hidden, version FROM m_photos.asset_account_state \
             WHERE asset_id = $1 AND account_id = $2",
        )
        .bind(id)
        .bind(who.account_id().unwrap().uuid())
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        found
    }

    async fn sql(db: &stube_db::Db, home: HouseholdId, statement: &'static str, a: Uuid, b: Uuid) {
        let mut tx = begin(db, home).await;
        sqlx::query(statement)
            .bind(a)
            .bind(b)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn mine(db: &stube_db::Db, home: HouseholdId, owner: &Principal) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = asset(&mut tx, owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        id
    }

    async fn share_file(
        db: &stube_db::Db,
        home: HouseholdId,
        maker: &Principal,
        file: Uuid,
        friend: &Principal,
    ) {
        let mut tx = begin(db, home).await;
        engine()
            .write(
                &mut tx,
                maker,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", file),
                    "viewer",
                    account(friend),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A Live Photo pair made by `maker`: `(still, still_file, clip, clip_file)`.
    async fn pair(
        db: &stube_db::Db,
        home: HouseholdId,
        maker: &Principal,
    ) -> (Uuid, Uuid, Uuid, Uuid) {
        let (still, clip, still_file) = live_photo(db, home, maker).await;
        (still, still_file, clip, file_of(db, home, clip).await)
    }

    fn statuses(body: &serde_json::Value) -> Vec<(String, String)> {
        body["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|result| {
                (
                    result["id"].as_str().unwrap().to_owned(),
                    result["status"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn pointers(body: &serde_json::Value) -> Vec<String> {
        body["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["pointer"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn state_route_is_write_scoped_and_replayed() {
        let route = crate::http::routes()
            .into_iter()
            .find(|route| route.method == http::Method::POST && route.path == "/assets/state")
            .expect("the state route is registered");

        assert_eq!(route.op.operation_id.as_deref(), Some("setAssetsState"));
        assert_eq!(route.meta.scope, stube_sdk::route::ScopeLevel::Write);
        assert_eq!(route.meta.idempotency, stube_sdk::IdempotencyMode::Replay);
    }

    #[test]
    fn set_state_tool_schema() {
        let tool = super::tool().unwrap();

        assert_eq!(tool.action, "set_state");
        assert_eq!(tool.title, "Set favourite or archived");
        assert_eq!(
            tool.annotations,
            stube_sdk::mcp::ToolAnnotations::new(false, false, true, false)
        );
        assert_eq!(tool.required_scopes("photos"), ["photos:write"]);
        let counterpart = tool.rest_counterpart.unwrap();
        assert_eq!(
            (counterpart.method.as_str(), counterpart.path.as_str()),
            ("POST", "/assets/state")
        );
        let input = &tool.input_schema;
        assert_eq!(input["properties"]["assets"]["minItems"], 1);
        assert_eq!(input["properties"]["assets"]["maxItems"], 500);
        assert_eq!(
            input["properties"]["assets"]["items"]["pattern"],
            "^stube:photos:asset:[0-9a-f-]{36}$"
        );
        assert!(input["properties"].get("hidden").is_none());
        assert_eq!(input["required"], serde_json::json!(["assets"]));
        assert_eq!(input["additionalProperties"], false);
        let output = tool.output_schema.to_string();
        assert!(output.contains("#/$defs/PhotosStateResult"), "{output}");
        assert!(!output.contains("#/components"), "{output}");
        assert_eq!(tool.output_trust, stube_sdk::mcp::OutputTrust::Trusted);
    }

    #[tokio::test]
    async fn favourite_only_for_caller() {
        let db = migrated().await;
        let home = household(db.db(), "State caller").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let id = mine(db.db(), home, &alice).await;
        share_file(
            db.db(),
            home,
            &alice,
            file_of(db.db(), home, id).await,
            &bob,
        )
        .await;
        let (a, b) = (
            gateway_app(db.db(), alice.clone()),
            gateway_app(db.db(), bob.clone()),
        );

        let (status, _, body) = post(
            &a,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(ids(&a, "favourites").await, [global(id)]);
        assert_eq!(ids(&b, "favourites").await, Vec::<String>::new());
        assert_eq!(ids(&b, "timeline").await, [global(id)]);
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, false, false, 1))
        );
        assert_eq!(row(db.db(), home, &bob, id).await, None);
    }

    /// The July month of `view` as the caller reads it, with `If-None-Match` when given.
    async fn month(app: &axum::Router, view: &str, if_none_match: Option<&str>) -> Reply {
        get_with_auth(
            app,
            &format!("/api/photos/v1/timeline/buckets/2026-07?view={view}"),
            if_none_match,
            Some("timeline-test"),
        )
        .await
    }

    /// `(id, archived)` of each item of `body`, in the order listed.
    fn archived_flags(body: &serde_json::Value) -> Vec<(String, bool)> {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["id"].as_str().unwrap().to_owned(),
                    item["archived"]
                        .as_bool()
                        .unwrap_or_else(|| panic!("an item without `archived`: {item}")),
                )
            })
            .collect()
    }

    /// The etag the bucket list gives July.
    async fn july_etag(app: &axum::Router, view: &str) -> String {
        let (status, _, body) = get_with_auth(
            app,
            &format!("/api/photos/v1/timeline/buckets?view={view}"),
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{view}: {body}");
        body["buckets"][0]["etag"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn bucket_items_carry_callers_archived() {
        let db = migrated().await;
        let home = household(db.db(), "State archived items").await;
        let alice = member(db.db(), home, "owner").await;
        let plain = mine(db.db(), home, &alice).await;
        let both = mine(db.db(), home, &alice).await;
        let favourite_only = mine(db.db(), home, &alice).await;
        let archived_only = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        post(
            &app,
            serde_json::json!({"assets": [global(both), global(favourite_only)], "favourite": true}),
        )
        .await;
        post(
            &app,
            serde_json::json!({"assets": [global(both), global(archived_only)], "archived": true}),
        )
        .await;
        let flags = |body: &serde_json::Value| {
            let mut flags = archived_flags(body);
            flags.sort();
            flags
        };
        let sorted = |mut list: Vec<(String, bool)>| {
            list.sort();
            list
        };

        let timeline = month(&app, "timeline", None).await;
        let archive = month(&app, "archive", None).await;
        let favourites = month(&app, "favourites", None).await;

        assert_eq!(
            flags(&timeline.2),
            sorted(vec![
                (global(plain), false),
                (global(favourite_only), false)
            ])
        );
        assert_eq!(
            flags(&archive.2),
            sorted(vec![(global(both), true), (global(archived_only), true)])
        );
        assert_eq!(
            flags(&favourites.2),
            sorted(vec![(global(both), true), (global(favourite_only), false)])
        );
    }

    #[tokio::test]
    async fn archived_flag_is_per_account() {
        let db = migrated().await;
        let home = household(db.db(), "State archived per account").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let id = mine(db.db(), home, &alice).await;
        share_file(
            db.db(),
            home,
            &alice,
            file_of(db.db(), home, id).await,
            &bob,
        )
        .await;
        let (a, b) = (
            gateway_app(db.db(), alice.clone()),
            gateway_app(db.db(), bob.clone()),
        );
        let before = july_etag(&b, "timeline").await;
        assert_eq!(
            archived_flags(&month(&b, "timeline", None).await.2),
            [(global(id), false)]
        );

        let (status, _, body) = post(
            &a,
            serde_json::json!({"assets": [global(id)], "archived": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            archived_flags(&month(&a, "archive", None).await.2),
            [(global(id), true)]
        );
        // For the member who did not archive it, the asset is neither archived nor changed.
        assert_eq!(
            archived_flags(&month(&b, "timeline", None).await.2),
            [(global(id), false)]
        );
        assert_eq!(
            month(&b, "archive", None).await.2["items"],
            serde_json::json!([])
        );
        assert_eq!(july_etag(&b, "timeline").await, before);
    }

    #[tokio::test]
    async fn cached_bucket_response_reflects_archive_change() {
        let db = migrated().await;
        let home = household(db.db(), "State archived cache").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;
        // Both the list and the month are read, so each is cached with its etag.
        let list_before = july_etag(&app, "favourites").await;
        let (status, headers, body) = month(&app, "favourites", None).await;
        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(archived_flags(&body), [(global(id), false)]);
        let old = headers[http::header::ETAG].to_str().unwrap().to_owned();
        assert_eq!(
            month(&app, "favourites", Some(&old)).await.0,
            http::StatusCode::NOT_MODIFIED
        );

        let (status, _, written) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "archived": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{written}");
        assert_ne!(july_etag(&app, "favourites").await, list_before);
        let (status, headers, body) = month(&app, "favourites", Some(&old)).await;
        assert_eq!(
            status,
            http::StatusCode::OK,
            "the old etag no longer matches: {body}"
        );
        assert_eq!(archived_flags(&body), [(global(id), true)]);
        let new = headers[http::header::ETAG].to_str().unwrap().to_owned();
        assert_ne!(new, old);
        // Nothing changed since, so the new etag is still current.
        assert_eq!(
            month(&app, "favourites", Some(&new)).await.0,
            http::StatusCode::NOT_MODIFIED
        );
    }

    async fn file_of(db: &stube_db::Db, home: HouseholdId, id: Uuid) -> Uuid {
        let mut tx = begin(db, home).await;
        let file = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        file
    }

    #[tokio::test]
    async fn mixed_visibility_reports_not_found() {
        let db = migrated().await;
        let home = household(db.db(), "State mixed").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let visible = mine(db.db(), home, &bob).await;
        let private = mine(db.db(), home, &alice).await;
        let unknown = Uuid::now_v7();
        let app = gateway_app(db.db(), bob.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({
                "assets": [global(private), global(unknown), global(visible), global(private)],
                "favourite": true,
            }),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(private), "not-found".to_owned()),
                (global(unknown), "not-found".to_owned()),
                (global(visible), "updated".to_owned()),
            ]
        );
        assert_eq!(row(db.db(), home, &bob, private).await, None);
        assert_eq!(row(db.db(), home, &alice, private).await, None);
        assert_eq!(
            row(db.db(), home, &bob, visible).await,
            Some((true, false, false, 1))
        );
    }

    #[tokio::test]
    async fn trashed_withheld_clip_and_hidden_are_not_found() {
        let db = migrated().await;
        let home = household(db.db(), "State withheld").await;
        let alice = member(db.db(), home, "owner").await;
        let trashed = mine(db.db(), home, &alice).await;
        sql(
            db.db(),
            home,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1 AND $2 = $2",
            trashed,
            trashed,
        )
        .await;
        let hidden = mine(db.db(), home, &alice).await;
        sql(
            db.db(),
            home,
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             SELECT household_id, id, $2, true FROM m_photos.assets WHERE id = $1",
            hidden,
            alice.account_id().unwrap().uuid(),
        )
        .await;
        let (_, _, clip, _) = pair(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({
                "assets": [global(trashed), global(clip), global(hidden)],
                "favourite": true,
            }),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert!(
            statuses(&body)
                .iter()
                .all(|(_, status)| status == "not-found"),
            "{body}"
        );
        assert_eq!(row(db.db(), home, &alice, trashed).await, None);
        assert_eq!(row(db.db(), home, &alice, clip).await, None);
        assert_eq!(
            row(db.db(), home, &alice, hidden).await,
            Some((false, false, true, 1))
        );
    }

    /// A clip whose pair no longer holds (it moved to another folder, so it is no longer next
    /// to its still) lists as an ordinary video, so the caller may favourite it like any other.
    #[tokio::test]
    async fn favourite_clip_whose_pair_no_longer_holds() {
        let db = migrated().await;
        let home = household(db.db(), "State stale pair").await;
        let alice = member(db.db(), home, "owner").await;
        let (still, _, clip, _) = pair(db.db(), home, &alice).await;
        sql(
            db.db(),
            home,
            "UPDATE m_photos.assets SET folder_path = 'moved' WHERE id = $1 AND $2 = $2",
            clip,
            clip,
        )
        .await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(clip), global(still)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(clip), "updated".to_owned()),
                (global(still), "updated".to_owned())
            ]
        );
        assert_eq!(
            row(db.db(), home, &alice, clip).await,
            Some((true, false, false, 1))
        );
    }

    #[tokio::test]
    async fn clip_only_viewer_can_favourite_clip() {
        let db = migrated().await;
        let home = household(db.db(), "State clip only").await;
        let owner = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let (still, _, clip, clip_file) = pair(db.db(), home, &owner).await;
        share_file(db.db(), home, &owner, clip_file, &friend).await;
        let app = gateway_app(db.db(), friend.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(clip), global(still)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(clip), "updated".to_owned()),
                (global(still), "not-found".to_owned()),
            ]
        );
        assert_eq!(
            row(db.db(), home, &friend, clip).await,
            Some((true, false, false, 1))
        );
        assert_eq!(row(db.db(), home, &friend, still).await, None);
    }

    #[tokio::test]
    async fn archive_moves_asset_out_of_timeline() {
        let db = migrated().await;
        let home = household(db.db(), "State archive").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        assert_eq!(ids(&app, "timeline").await, [global(id)]);

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "archived": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(ids(&app, "timeline").await, Vec::<String>::new());
        assert_eq!(ids(&app, "archive").await, [global(id)]);
        let (_, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "archived": false}),
        )
        .await;
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(ids(&app, "timeline").await, [global(id)]);
    }

    fn link_principal(home: HouseholdId, object: Uuid) -> Principal {
        let _ = object;
        Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read", "photos:write"]
                .into_iter()
                .collect(),
        )
    }

    #[tokio::test]
    async fn link_principal_state_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "State link").await;
        let owner = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), link_principal(home, id));

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
        assert_eq!(row(db.db(), home, &owner, id).await, None);
    }

    #[tokio::test]
    async fn principal_without_account_state_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "State accountless").await;
        let owner = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &owner).await;
        let service = Principal::mint(
            PrincipalKind::Service,
            Jti::new("service"),
            ["core:read", "core:write", "photos:read", "photos:write"]
                .into_iter()
                .collect(),
        )
        .with_household_id(home);

        // The service's own guard, which the gateway normally answers first with a 401.
        let refused = super::ensure_member(&service).unwrap_err();
        assert_eq!(refused.status(), http::StatusCode::FORBIDDEN);
        let app = gateway_app(db.db(), service);
        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;
        assert!(status.is_client_error(), "{body}");
        assert_eq!(row(db.db(), home, &owner, id).await, None);
    }

    /// An asset of `owner` whose content is `byte` repeated.
    async fn copy(db: &stube_db::Db, home: HouseholdId, owner: &Principal, byte: u8) -> Uuid {
        let id = mine(db, home, owner).await;
        content(db, home, id, byte).await;
        id
    }

    async fn content(db: &stube_db::Db, home: HouseholdId, id: Uuid, byte: u8) {
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET content_blake3 = $2 WHERE id = $1")
            .bind(id)
            .bind(vec![byte; 32])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn unarchive_clears_every_copy() {
        let db = migrated().await;
        let home = household(db.db(), "State copies").await;
        let alice = member(db.db(), home, "owner").await;
        let first = copy(db.db(), home, &alice, 1).await;
        let second = copy(db.db(), home, &alice, 1).await;
        let other = copy(db.db(), home, &alice, 2).await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(second)], "archived": true}),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(second), "updated".to_owned())]);
        for id in [first, second] {
            assert_eq!(
                row(db.db(), home, &alice, id).await.map(|r| r.1),
                Some(true)
            );
        }
        assert_eq!(row(db.db(), home, &alice, other).await, None);

        post(
            &app,
            serde_json::json!({"assets": [global(first)], "archived": false}),
        )
        .await;

        for id in [first, second] {
            assert_eq!(
                row(db.db(), home, &alice, id).await.map(|r| r.1),
                Some(false)
            );
        }
        assert_eq!(ids(&app, "archive").await, Vec::<String>::new());
        assert!(ids(&app, "timeline").await.contains(&global(first)));
    }

    #[tokio::test]
    async fn invisible_copies_are_not_written() {
        let db = migrated().await;
        let home = household(db.db(), "State invisible").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let own = copy(db.db(), home, &alice, 1).await;
        let bobs = copy(db.db(), home, &bob, 1).await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(own), global(bobs)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(own), "updated".to_owned()),
                (global(bobs), "not-found".to_owned())
            ]
        );
        assert_eq!(row(db.db(), home, &alice, bobs).await, None);
    }

    #[tokio::test]
    async fn a_view_only_copy_is_written_only_when_named() {
        let db = migrated().await;
        let home = household(db.db(), "State view only").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let own = copy(db.db(), home, &alice, 1).await;
        let shared = copy(db.db(), home, &bob, 1).await;
        let mut tx = begin(db.db(), home).await;
        engine()
            .write(
                &mut tx,
                &bob,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("photos/asset", shared),
                    "viewer",
                    SubjectRef::new("core/account", alice.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), alice.clone());

        post(
            &app,
            serde_json::json!({"assets": [global(own)], "favourite": true}),
        )
        .await;
        assert_eq!(row(db.db(), home, &alice, shared).await, None);

        post(
            &app,
            serde_json::json!({"assets": [global(shared)], "archived": true}),
        )
        .await;
        for id in [own, shared] {
            assert_eq!(
                row(db.db(), home, &alice, id).await.map(|r| r.1),
                Some(true)
            );
        }
    }

    /// Copies of a Live Photo are the stills whose clips also match.
    #[tokio::test]
    async fn only_the_same_pair_is_written() {
        let db = migrated().await;
        let home = household(db.db(), "State pairs").await;
        let alice = member(db.db(), home, "owner").await;
        let mut pairs = Vec::new();
        for clip_byte in [2, 2, 3] {
            let (still, _, clip, _) = pair(db.db(), home, &alice).await;
            content(db.db(), home, still, 1).await;
            content(db.db(), home, clip, clip_byte).await;
            pairs.push(still);
        }
        let plain = copy(db.db(), home, &alice, 1).await;
        let app = gateway_app(db.db(), alice.clone());

        post(
            &app,
            serde_json::json!({"assets": [global(pairs[0])], "favourite": true}),
        )
        .await;

        let mut written = Vec::new();
        for id in [pairs[0], pairs[1], pairs[2], plain] {
            written.push(row(db.db(), home, &alice, id).await.is_some());
        }
        assert_eq!(written, [true, true, false, false]);
    }

    /// A Live Photo the caller only sees, through a tuple on each half, is still a pair: a
    /// change to it does not reach a plain photo with the same still.
    #[tokio::test]
    async fn a_shared_live_photo_is_not_a_plain_photo() {
        let db = migrated().await;
        let home = household(db.db(), "State shared pair").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let (still, _, clip, _) = pair(db.db(), home, &alice).await;
        content(db.db(), home, still, 1).await;
        content(db.db(), home, clip, 2).await;
        let plain = copy(db.db(), home, &bob, 1).await;
        let mut tx = begin(db.db(), home).await;
        let viewers = [still, clip].map(|id| {
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", id),
                "viewer",
                account(&bob),
            ))
        });
        engine()
            .write(&mut tx, &alice, &viewers, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), bob.clone());

        let (_, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(still)], "favourite": true}),
        )
        .await;

        assert_eq!(statuses(&body), [(global(still), "updated".to_owned())]);
        assert_eq!(row(db.db(), home, &bob, plain).await, None);
    }

    struct Call {
        principal: Principal,
        scope: stube_sdk::scope::TxScope,
    }

    impl stube_sdk::mcp::ToolCallCtx for Call {
        fn principal(&self) -> &Principal {
            &self.principal
        }

        fn scope(&self) -> &stube_sdk::scope::TxScope {
            &self.scope
        }

        fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}

        fn is_cancelled(&self) -> bool {
            false
        }
    }

    #[tokio::test]
    async fn the_tool_writes_every_copy_too() {
        let db = migrated().await;
        let home = household(db.db(), "State tool").await;
        let alice = member(db.db(), home, "owner").await;
        let first = copy(db.db(), home, &alice, 1).await;
        let second = copy(db.db(), home, &alice, 1).await;
        let call = Call {
            principal: alice.clone(),
            scope: stube_sdk::scope::TxScope::for_job(home, "test"),
        };

        let result = super::call_tool(
            &context_with(db.db(), false),
            &call,
            serde_json::json!({"assets": [global(first)], "favourite": true}),
        )
        .await
        .unwrap();

        assert_eq!(statuses(&result), [(global(first), "updated".to_owned())]);
        assert_eq!(
            row(db.db(), home, &alice, second).await.map(|r| r.0),
            Some(true)
        );
    }

    #[tokio::test]
    async fn retried_state_replays() {
        let db = migrated().await;
        stube_db::migrate::migrate(db.db(), &[stube_gateway::migrations()])
            .await
            .unwrap();
        let home = household(db.db(), "State replay").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let idempotency: Arc<dyn stube_sdk::Idempotency> = Arc::new(
            stube_gateway::PgIdempotency::new(
                db.db().clone(),
                Arc::new(stube_testkit::fakes::NoSealer),
            )
            .unwrap(),
        );
        let app = gateway_app_idempotent(db.db(), alice.clone(), false, &idempotency);
        let body = serde_json::json!({"assets": [global(id)], "favourite": true}).to_string();

        let first = post_with(&app, &body, Some("retry-1")).await;
        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        sql(
            db.db(),
            home,
            "UPDATE m_photos.asset_account_state SET favourite = false WHERE asset_id = $1 AND $2 = $2",
            id,
            id,
        )
        .await;
        let again = post_with(&app, &body, Some("retry-1")).await;

        assert_eq!(again.0, http::StatusCode::OK);
        assert_eq!(again.2, first.2);
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(
            row(db.db(), home, &alice, id).await.map(|row| row.0),
            Some(false)
        );
    }

    #[tokio::test]
    async fn state_change_publishes_no_event() {
        // The test context declares no `events` capability, so a publish would fail the
        // request; the change still succeeds.
        let db = migrated().await;
        let home = household(db.db(), "State events").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice);

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
    }

    #[tokio::test]
    async fn state_change_moves_bucket_etag_for_caller_only() {
        let db = migrated().await;
        let home = household(db.db(), "State etag").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let id = mine(db.db(), home, &alice).await;
        share_file(
            db.db(),
            home,
            &alice,
            file_of(db.db(), home, id).await,
            &bob,
        )
        .await;
        let (a, b) = (
            gateway_app(db.db(), alice.clone()),
            gateway_app(db.db(), bob),
        );
        let (before_a, before_b) = (etag(&a, "timeline").await, etag(&b, "timeline").await);

        let (status, _, body) = post(
            &a,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_ne!(etag(&a, "timeline").await, before_a);
        assert_eq!(etag(&b, "timeline").await, before_b);
    }

    #[tokio::test]
    async fn unchanged_value_keeps_version() {
        let db = migrated().await;
        let home = household(db.db(), "State unchanged").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        let favourite = serde_json::json!({"assets": [global(id)], "favourite": true});
        post(&app, favourite.clone()).await;
        let before = etag(&app, "favourites").await;

        let (status, _, body) = post(&app, favourite.clone()).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, false, false, 1))
        );
        assert_eq!(etag(&app, "favourites").await, before);
        let (_, _, off) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": false, "archived": false}),
        )
        .await;
        assert_eq!(statuses(&off), [(global(id), "updated".to_owned())]);
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((false, false, false, 2))
        );
        assert_ne!(etag(&app, "favourites").await, before);
    }

    /// The backend that runs a write for `id`'s first state row waits on the lock another
    /// uncommitted first write holds. This watches `pg_stat_activity` until exactly that
    /// statement (an `INSERT` into the state table, not the holder's `pid`) is in a lock wait,
    /// so no test relies on timing.
    async fn wait_for_blocked_insert(db: &stube_db::Db, home: HouseholdId, holder: i32) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let mut tx = begin(db, home).await;
            let blocked: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE pid <> $1 AND wait_event_type = 'Lock' \
                   AND query LIKE 'INSERT INTO m_photos.asset_account_state%'",
            )
            .bind(holder)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            if blocked > 0 {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "the second write never blocked on the first"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    /// Two members of one account write the first state row of one asset at once: A sets
    /// `favourite` and holds its transaction open, B sets `archived` through the real route.
    /// The test proves B is blocked on A's uncommitted row (a lock wait on an `INSERT` into
    /// the state table seen in `pg_stat_activity`), commits A, and then expects B to have
    /// merged into A's row instead of dropping its flag.
    #[tokio::test]
    async fn concurrent_first_writes_keep_both_flags() {
        let db = migrated().await;
        let home = household(db.db(), "State concurrent").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        let account = alice.account_id().unwrap().uuid();
        let mut a = begin(db.db(), home).await;
        let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(a.conn())
            .await
            .unwrap();
        let favourite = super::PhotosSetStateRequest {
            assets: Vec::new(),
            favourite: Some(true),
            archived: None,
        };
        super::write(&mut a, account, &[id], &favourite)
            .await
            .unwrap();
        let second = app.clone();
        let b = tokio::spawn(async move {
            post(
                &second,
                serde_json::json!({"assets": [global(id)], "archived": true}),
            )
            .await
        });

        wait_for_blocked_insert(db.db(), home, holder).await;
        assert!(!b.is_finished(), "B finished while A held the row");
        a.commit().await.unwrap();
        let (status, _, body) = b.await.unwrap();

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(id), "updated".to_owned())]);
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, true, false, 2))
        );
    }

    #[tokio::test]
    async fn omitted_flag_is_preserved_on_update() {
        let db = migrated().await;
        let home = household(db.db(), "State omitted").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice.clone());
        post(
            &app,
            serde_json::json!({"assets": [global(id)], "favourite": true}),
        )
        .await;
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, false, false, 1))
        );

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(id)], "archived": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            row(db.db(), home, &alice, id).await,
            Some((true, true, false, 2))
        );
    }

    #[tokio::test]
    async fn noop_write_keeps_version_and_creates_no_row() {
        let db = migrated().await;
        let home = household(db.db(), "State noop").await;
        let alice = member(db.db(), home, "owner").await;
        let (fresh, set) = (
            mine(db.db(), home, &alice).await,
            mine(db.db(), home, &alice).await,
        );
        let app = gateway_app(db.db(), alice.clone());
        post(
            &app,
            serde_json::json!({"assets": [global(set)], "archived": true}),
        )
        .await;
        let before = etag(&app, "timeline").await;

        let (status, _, body) = post(
            &app,
            serde_json::json!({
                "assets": [global(fresh), global(set)], "favourite": false
            }),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(
            statuses(&body),
            [
                (global(fresh), "updated".to_owned()),
                (global(set), "updated".to_owned())
            ]
        );
        assert_eq!(row(db.db(), home, &alice, fresh).await, None);
        assert_eq!(
            row(db.db(), home, &alice, set).await,
            Some((false, true, false, 1))
        );
        assert_eq!(etag(&app, "timeline").await, before);
    }

    /// Batches over the same assets in opposite orders, repeated on fresh assets so each
    /// round starts from missing rows, all finish: rows are always locked in one order.
    #[tokio::test]
    async fn concurrent_batches_do_not_deadlock() {
        let db = migrated().await;
        let home = household(db.db(), "State deadlock").await;
        let alice = member(db.db(), home, "owner").await;
        let app = gateway_app(db.db(), alice.clone());
        for round in 0..15 {
            let mut ids = Vec::new();
            for _ in 0..3 {
                ids.push(mine(db.db(), home, &alice).await);
            }
            let forward: Vec<String> = ids.iter().map(|id| global(*id)).collect();
            let backward: Vec<String> = forward.iter().rev().cloned().collect();
            let (a, b) = (app.clone(), app.clone());
            let first = tokio::spawn(async move {
                post(
                    &a,
                    serde_json::json!({"assets": forward, "favourite": true}),
                )
                .await
            });
            let second = tokio::spawn(async move {
                post(
                    &b,
                    serde_json::json!({"assets": backward, "archived": true}),
                )
                .await
            });

            let both = tokio::time::timeout(std::time::Duration::from_secs(30), async {
                (first.await.unwrap(), second.await.unwrap())
            })
            .await
            .expect("the batches deadlocked");

            assert_eq!(
                both.0.0,
                http::StatusCode::OK,
                "round {round}: {}",
                both.0.2
            );
            assert_eq!(
                both.1.0,
                http::StatusCode::OK,
                "round {round}: {}",
                both.1.2
            );
            for id in ids {
                assert_eq!(
                    row(db.db(), home, &alice, id).await.map(|r| (r.0, r.1)),
                    Some((true, true)),
                    "round {round}"
                );
            }
        }
    }

    #[tokio::test]
    async fn validation_problems() {
        let db = migrated().await;
        let home = household(db.db(), "State validation").await;
        let alice = member(db.db(), home, "owner").await;
        let id = mine(db.db(), home, &alice).await;
        let app = gateway_app(db.db(), alice);
        let many: Vec<String> = (0..501).map(|_| global(Uuid::now_v7())).collect();
        let cases: [(serde_json::Value, &[&str]); 9] = [
            (
                serde_json::json!({"assets": many, "favourite": true}),
                &["/assets"],
            ),
            (
                serde_json::json!({"assets": [], "favourite": true}),
                &["/assets"],
            ),
            (serde_json::json!({"assets": [global(id)]}), &[""]),
            (
                serde_json::json!({"assets": [global(id)], "hidden": true}),
                &["/hidden"],
            ),
            (
                serde_json::json!({"assets": [global(id)], "favourite": true, "colour": 1}),
                &["/colour"],
            ),
            (
                serde_json::json!({"assets": [global(id), format!("stube:files:file:{}", Uuid::now_v7())], "favourite": true}),
                &["/assets/1"],
            ),
            (
                serde_json::json!({"assets": [global(id), "stube:photos:asset:nope", global(id), "stube:photos:asset:"], "favourite": true}),
                &["/assets/1", "/assets/3"],
            ),
            (
                serde_json::json!({"assets": "x", "favourite": true}),
                &["/assets"],
            ),
            (
                serde_json::json!({"assets": [7], "favourite": true}),
                &["/assets/0"],
            ),
        ];

        for (request, expected) in cases {
            let (status, _, body) = post(&app, request.clone()).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{request}: {body}");
            assert_eq!(body["type"], "urn:stube:problem:validation", "{request}");
            assert_eq!(pointers(&body), expected, "{request}: {body}");
        }
        let (status, _, body) = post_with(&app, "not json", None).await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
    }

    #[tokio::test]
    async fn other_household_assets_are_not_found() {
        let db = migrated().await;
        let one = household(db.db(), "State one").await;
        let two = household(db.db(), "State two").await;
        let alice = member(db.db(), one, "owner").await;
        let carol = member(db.db(), two, "owner").await;
        let theirs = mine(db.db(), two, &carol).await;
        let app = gateway_app(db.db(), alice.clone());

        let (status, _, body) = post(
            &app,
            serde_json::json!({"assets": [global(theirs)], "favourite": true}),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(statuses(&body), [(global(theirs), "not-found".to_owned())]);
        assert_eq!(row(db.db(), two, &carol, theirs).await, None);
    }
}
