use axum::body::Bytes;
use axum::extract::State;
use axum::http::Method;
use axum::routing::{get, put};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::ModuleCtx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::principal::Principal;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec};
use stube_sdk::scope::TxScope;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::http::{json_response, problem_response};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use stube_sdk::{AccountId, HouseholdId, IdempotencyMode};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const PATH: &str = "/album-handoff";
const LIMIT: usize = 1024;
const TTL: Duration = Duration::from_secs(120);
type Key = (HouseholdId, AccountId);

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PhotosSuggestAlbum {
    album: String,
}

#[derive(Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PhotosAlbumPending {
    pending: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PhotosAlbumSuggestion {
    album: String,
    #[schema(format = DateTime)]
    expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    album: Uuid,
    deadline: Instant,
    expires_at: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Store(Arc<Mutex<HashMap<Key, Entry>>>);

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn key(scope: &TxScope, principal: &Principal) -> Result<Key, Problem> {
    crate::state::ensure_member(principal)?;
    Ok((
        scope.household(),
        principal.account_id().ok_or_else(missing)?,
    ))
}

impl Store {
    fn remember(
        &self,
        key: Key,
        album: Uuid,
        clock: impl FnOnce() -> Instant,
    ) -> Result<(), Problem> {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = clock();
        entries.retain(|_, entry| entry.deadline > now);
        if let Some(entry) = entries.get(&key) {
            return if entry.album == album {
                Ok(())
            } else {
                Err(Problem::core(CoreProblem::Conflict))
            };
        }
        if entries.len() >= LIMIT {
            return Err(Problem::core(CoreProblem::NotReady));
        }
        let expires_at = (OffsetDateTime::now_utc() + TTL)
            .format(&Rfc3339)
            .map_err(|e| Problem::internal(&e))?;
        entries.insert(
            key,
            Entry {
                album,
                deadline: now + TTL,
                expires_at,
            },
        );
        Ok(())
    }

    fn current(&self, key: Key, clock: impl FnOnce() -> Instant) -> Result<Entry, Problem> {
        let entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries
            .get(&key)
            .filter(|entry| entry.deadline > clock())
            .cloned()
            .ok_or_else(missing)
    }

    async fn suggest(
        &self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        principal: &Principal,
        request: PhotosSuggestAlbum,
    ) -> Result<PhotosAlbumPending, Problem> {
        let key = key(scope, principal)?;
        let id = crate::downloads::asked_album(&request.album)?;
        crate::albums::get_album(ctx, scope, principal, id).await?;
        self.remember(key, id, Instant::now)?;
        Ok(PhotosAlbumPending { pending: true })
    }

    async fn review(
        &self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        principal: &Principal,
    ) -> Result<PhotosAlbumSuggestion, Problem> {
        let key = key(scope, principal)?;
        let entry = self.current(key, Instant::now)?;
        let album = crate::albums::get_album(ctx, scope, principal, entry.album).await?;
        // Authorization may have outlived the suggestion.
        if self.current(key, Instant::now)? != entry {
            return Err(missing());
        }
        Ok(PhotosAlbumSuggestion {
            album: album.id,
            expires_at: entry.expires_at,
        })
    }

    pub(crate) async fn call(
        &self,
        ctx: &ModuleCtx,
        tool: &dyn ToolCallCtx,
        action: &str,
        args: Value,
    ) -> Result<Value, Problem> {
        if action == "suggest_album" {
            let request = serde_json::from_value(args).map_err(|_| invalid())?;
            serde_json::to_value(
                self.suggest(ctx, tool.scope(), tool.principal(), request)
                    .await?,
            )
        } else {
            serde_json::to_value(self.review(ctx, tool.scope(), tool.principal()).await?)
        }
        .map_err(|e| Problem::internal(&e))
    }
}

fn invalid() -> Problem {
    Problem::validation([FieldError::new("/album", "expected only an album id")])
}

async fn write(
    State(ctx): State<ModuleCtx>,
    Extension(store): Extension<Store>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<PhotosAlbumPending>, Problem> {
    // Serde also accepts positional arrays for structs. Only the named object is valid.
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    let request = serde_json::from_slice(&body).map_err(|_| invalid())?;
    store
        .suggest(
            &ctx,
            &TxScope::from_principal(&principal)?,
            &principal,
            request,
        )
        .await
        .map(Json)
}

async fn read(
    State(ctx): State<ModuleCtx>,
    Extension(store): Extension<Store>,
    principal: HouseholdPrincipal,
) -> Result<impl axum::response::IntoResponse, Problem> {
    let result = store
        .review(&ctx, &TxScope::from_principal(&principal)?, &principal)
        .await?;
    Ok(([("cache-control", "no-store")], Json(result)))
}

pub(crate) fn routes(store: &Store) -> [RouteSpec; 2] {
    let mut components = Components::new();
    components
        .schemas
        .insert("PhotosSuggestAlbum".into(), PhotosSuggestAlbum::schema());
    components
        .schemas
        .insert("PhotosAlbumPending".into(), PhotosAlbumPending::schema());
    components.schemas.insert(
        "PhotosAlbumSuggestion".into(),
        PhotosAlbumSuggestion::schema(),
    );
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".into(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "PhotosSuggestAlbum",
        ))))
        .into(),
    );
    let suggest = OperationBuilder::new()
        .tag("photos")
        .operation_id(Some("suggestAlbum"))
        .request_body(Some(body))
        .response(
            "200",
            json_response("Awaiting review in Photos", "PhotosAlbumPending"),
        )
        .response("400", problem_response("Invalid album ID"))
        .response("404", problem_response("Album unavailable"))
        .response("409", problem_response("Another suggestion is pending"))
        .response("503", problem_response("Suggestion capacity reached"))
        .build();
    let review = OperationBuilder::new()
        .tag("photos")
        .operation_id(Some("getAlbumSuggestion"))
        .response(
            "200",
            json_response("Pending album for this member", "PhotosAlbumSuggestion"),
        )
        .response("404", problem_response("No available suggestion"))
        .build();
    [
        RouteSpec::new(
            1,
            Method::PUT,
            PATH,
            put(write).layer(Extension(store.clone())),
            suggest,
        )
        .with_components(components.clone())
        .with_meta(RouteMeta::rest(&Method::PUT).with_idempotency(IdempotencyMode::None)),
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(read).layer(Extension(store.clone())),
            review,
        )
        .with_components(components),
    ]
}

pub(crate) fn tools() -> Result<[ToolSpec; 2], IncompleteTool> {
    Ok([
        ToolSpec::builder("suggest_album","Suggest an album","Suggest one global Photos album ID for your review in Photos for two minutes. This does not open, share or download anything.").title_in("de", "Album vorschlagen")
        .input_schema(json!(PhotosSuggestAlbum::schema()))
        .output_schema(json!(PhotosAlbumPending::schema()))
        .annotations(ToolAnnotations::new(false,false,true,false))
        .output_trust(OutputTrust::UserControlled).rest_counterpart("PUT",PATH).build()?,
        ToolSpec::builder("get_album_suggestion","Check album suggestion","Read your pending album ID and expiry. This does not open or download the album.").title_in("de", "Albumvorschlag prüfen")
        .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
        .output_schema(json!(PhotosAlbumSuggestion::schema()))
        .annotations(ToolAnnotations::new(true,false,true,false))
        .output_trust(OutputTrust::UserControlled).rest_counterpart("GET",PATH).build()?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member() -> Key {
        (
            HouseholdId::from_uuid(Uuid::now_v7()).unwrap(),
            AccountId::from_uuid(Uuid::now_v7()).unwrap(),
        )
    }

    #[test]
    fn album_suggestion_is_private_and_expires() {
        let store = Store::default();
        let now = Instant::now();
        let key = member();
        let album = Uuid::now_v7();
        store.remember(key, album, || now).unwrap();
        assert!(Store::default().current(key, || now).is_err());
        for _ in 1..LIMIT {
            store.remember(member(), album, || now).unwrap();
        }
        assert_eq!(
            store
                .remember(member(), album, || now)
                .unwrap_err()
                .status(),
            503
        );
        assert_eq!(store.current(key, || now + TTL).unwrap_err().status(), 404);
        store.remember(member(), album, || now + TTL).unwrap();
    }

    #[test]
    fn album_retry_cannot_replace_or_extend() {
        let store = Store::default();
        let key = member();
        let now = Instant::now();
        let first = Uuid::now_v7();
        let second = Uuid::now_v7();
        std::thread::scope(|s| {
            let a = s.spawn(|| store.remember(key, first, || now));
            let b = s.spawn(|| store.remember(key, second, || now));
            let (winner, loser) = match (a.join().unwrap(), b.join().unwrap()) {
                (Ok(()), Err(e)) => (first, e),
                (Err(e), Ok(())) => (second, e),
                _ => panic!("exactly one suggestion must succeed"),
            };
            assert_eq!(loser.status(), 409);
            let original = store.current(key, || now).unwrap();
            assert_eq!(original.album, winner);
            store
                .remember(key, winner, || now + Duration::from_secs(119))
                .unwrap();
            assert_eq!(store.current(key, || now).unwrap(), original);
            assert!(
                store
                    .current(key, || now + Duration::from_secs(120))
                    .is_err()
            );
        });
    }
}
