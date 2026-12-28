//! Recheck a Mac draft's destination before transfer and again when attaching it.

use super::{
    Bytes, Chain, CoreProblem, Deserialize, ETag, Extension, FieldError, HouseholdPrincipal,
    HouseholdTx, IfMatch, IntoResponse, Json, ModuleCtx, Path, Principal, Problem, ReplaceContent,
    Response, State, StatusCode, TxScope, Uuid, blob_hash, not_found, publish, read_only, replace,
    sqlx, writable_file,
};
use crate::tree::AuthzView;
use http::{HeaderMap, header::IF_MATCH};
use stube_sdk::StoredResponse;
use stube_sdk::openapi::openapi::path::Operation;

// Serde also accepts positional arrays for structs. These forms require named fields.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Object<T> {
    #[serde(flatten)]
    fields: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Guard {
    Check(Object<Destination>),
    Guarded(Object<Publication>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Destination {
    parent: Uuid,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    parent: Uuid,
    name: String,
    blob: String,
}

pub(super) async fn replace_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    if_match: IfMatch,
    headers: HeaderMap,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    if let Ok(request) = serde_json::from_slice::<ReplaceContent>(&body) {
        if let Some(Extension(stored)) = replay {
            return crate::nodes::original(stored);
        }
        let (item, version) = replace(&ctx, &principal, id, request, &if_match).await?;
        return Ok((
            ETag::strong(version.try_into().unwrap_or_default()),
            Json(item),
        )
            .into_response());
    }
    let guard: Guard = serde_json::from_slice(&body).map_err(|_| {
        Problem::validation([FieldError::new("", "Expected blob, check or guarded")])
    })?;
    let (destination, blob) = match guard {
        Guard::Check(check) => {
            if headers.contains_key("idempotency-key") {
                return Err(Problem::validation([FieldError::new(
                    "Idempotency-Key",
                    "Omit for a fresh destination check",
                )]));
            }
            (check.fields, None)
        }
        Guard::Guarded(guarded) => {
            let Publication { parent, name, blob } = guarded.fields;
            (Destination { parent, name }, Some(blob))
        }
    };
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    // Follow moves' root-to-leaf order, then hold the authorization revision through commit.
    crate::nodes::lock_move(&mut tx, id, None).await?;
    ctx.authz()?.write(&mut tx, &principal, &[], &[]).await?;
    let file = writable_file(&ctx, &mut tx, &principal, id).await?;
    if file.origin != "managed" {
        return Err(read_only());
    }
    crate::dav::locks::check_rest_lock(&mut tx, &principal, id).await?;
    destination.check(&ctx, &mut tx, &principal, id).await?;
    let expected = format!("\"{}\"", file.content_version);
    if let Some(Extension(stored)) = replay {
        if stored.status == 200
            && !stored
                .headers
                .iter()
                .any(|(name, value)| name == "etag" && value == &expected)
        {
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        }
        return crate::nodes::original(stored);
    }
    if !headers
        .get_all(IF_MATCH)
        .iter()
        .map(http::HeaderValue::as_bytes)
        .eq([expected.as_bytes()])
    {
        return Err(Problem::core(CoreProblem::PreconditionFailed));
    }
    let Some(blob) = blob else {
        tx.rollback().await?;
        return Ok((
            StatusCode::NO_CONTENT,
            [(http::header::CACHE_CONTROL, "no-store")],
        )
            .into_response());
    };
    let hash = blob_hash(&blob)?;
    let request = ReplaceContent {
        blob,
        media_type: None,
        modified_at: None,
    };
    let (item, version) = publish(&ctx, &principal, id, tx, file, request, hash).await?;
    if item.content_version != version {
        return Err(Problem::core(CoreProblem::PreconditionFailed));
    }
    Ok((
        ETag::strong(item.content_version.try_into().unwrap_or_default()),
        Json(item),
    )
        .into_response())
}

impl Destination {
    async fn check(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        id: Uuid,
    ) -> Result<(), Problem> {
        let chain = Chain::load(tx, id)
            .await?
            .filter(Chain::is_live)
            .ok_or_else(not_found)?;
        let home: Option<Uuid> = sqlx::query_scalar(
            "SELECT root_id FROM m_files.spaces WHERE household_id = core.current_household()
             AND kind = 'home' AND account_id = $1 FOR SHARE",
        )
        .bind(crate::spaces::home_owner(principal))
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        // Match only the parent stat exposes, even for an editor with a direct file grant.
        let view = AuthzView {
            authz: ctx.authz()?,
            principal,
        };
        let path = chain.visible(tx, &view).await?.ok_or_else(not_found)?;
        if path.parent().map(|parent| parent.id) != Some(self.parent)
            || chain.node().name != self.name
            || home != chain.nodes().last().map(|root| root.id)
        {
            return Err(Problem::core(CoreProblem::PreconditionFailed));
        }
        Ok(())
    }
}

pub(super) fn operation() -> Operation {
    use serde_json::json;
    let text = json!({"type":"string"});
    let parent = json!({"type":"string","format":"uuid"});
    serde_json::from_value(json!({
        "operationId":"replaceFileContent", "tags":["files"],
        "description":"Ordinary blob retries keep legacy replay behavior. Guarded retries recheck permission. Send exactly one form: blob with optional media_type and modified_at, check alone, or guarded alone. Both nested forms require the exact name, direct folder UUID in your Home and one quoted content version in If-Match. Omit Idempotency-Key for check. Only a fresh 204 permits upload. Repeat the conditions with guarded and the uploaded blob. Never fall back to blob after refusal.",
        "parameters":[{"in":"header","name":"If-Match","required":false,"schema":text}],
        "requestBody":{"required":true,"content":{"application/json":{"schema":{
            "type":"object","additionalProperties":false,
            "properties":{
                "blob":text,"media_type":text,"modified_at":{"type":"string","format":"date-time"},
                "check":{"type":"object","required":["parent","name"],"additionalProperties":false,
                    "properties":{"parent":parent,"name":text}},
                "guarded":{"type":"object","required":["parent","name","blob"],"additionalProperties":false,
                    "properties":{"parent":parent,"name":text,"blob":text}}
            }
        }}}},
        "responses":{
            "200":{"description":"Replaced file","headers":{"ETag":{"description":"Content version this replacement left the file at","schema":text}},
                   "content":{"application/json":{"schema":{"$ref":"#/components/schemas/FilesNode"}}}},
            "204":{"description":"Destination checked without attachment"},
            "412":{"description":"Destination or content version changed"}
        }
    })).unwrap_or_default()
}
