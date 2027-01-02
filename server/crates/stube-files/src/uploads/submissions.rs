//! An upload link names one destination. Never expose a node, conflict or blob receipt.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::body::Body;
use axum::extract::Query;
use futures_util::StreamExt as _;
use http::header::CONTENT_LENGTH;
use http::{HeaderMap, HeaderValue};
use serde::Deserialize;
use stube_sdk::{AuthMethods, ByteStream, PrincipalKind, ScopeLevel};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::tree::randomly_named;

use super::{
    Chain, CoreProblem, Grant, HouseholdPrincipal, HouseholdTx, Kind, Method, ModuleCtx, Name,
    OnConflict, OperationBuilder, Path, Principal, Problem, Resolved, RouteMeta, RouteSpec, State,
    StatusCode, TxScope, Uuid, Verb, attach, budget, content_version, folder_object, hint,
    insert_file, not_found, post, published, read_only, resolve_name, store_meta,
};
use stube_sdk::openapi::openapi::{
    Content, RefOr, Required,
    path::{Parameter, ParameterIn},
    request_body::RequestBody,
    response::Response as ApiResponse,
    schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type},
};

/// The largest file a guest may send.
const MAX_FILE: usize = 100 * 1024 * 1024;

/// How many guest uploads the server receives at once, over all links, so that they
/// cannot use up what signed-in people need.
const MAX_GUEST_UPLOADS: usize = 8;

/// A body that brings nothing for this long has stalled.
const STALL: Duration = Duration::from_secs(60);

/// The longest one upload may take, however steadily it trickles.
const LONGEST: Duration = Duration::from_hours(2);

#[derive(Deserialize)]
struct Submission {
    name: String,
}

pub(super) fn route() -> RouteSpec {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/octet-stream".to_owned(),
        Content::new(Some(RefOr::T(Schema::Object(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
                .build(),
        ))))
        .into(),
    );
    let parameter = |name: &str, location, description: &str| {
        let mut param = Parameter::new(name);
        param.parameter_in = location;
        param.required = Required::True;
        param.description = Some(description.to_owned());
        param.schema =
            Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
        param
    };
    RouteSpec::new(
        1,
        Method::POST,
        "/submissions/{id}",
        post(submit).layer(Extension(Arc::new(Semaphore::new(MAX_GUEST_UPLOADS)))),
        OperationBuilder::new()
            .operation_id(Some("submitFile"))
            .tag("files")
            .parameter(parameter(
                "id",
                ParameterIn::Path,
                "The destination folder’s module-local UUID",
            ))
            .parameter(parameter(
                "name",
                ParameterIn::Query,
                "The filename, renamed automatically on conflict",
            ))
            .parameter({
                let mut key = parameter(
                    "Idempotency-Key",
                    ParameterIn::Header,
                    "A quoted string that makes a retry of the same file safe",
                );
                key.required = Required::False;
                key
            })
            .request_body(Some(body))
            .response(
                "204",
                ApiResponse::new("One file received. No file details are returned."),
            )
            .build(),
    )
    .with_meta(
        RouteMeta::rest(&Method::POST)
            .with_scope(ScopeLevel::Submit)
            .with_auth(AuthMethods::Bearer)
            .with_body_limit(MAX_FILE)
            // The gateway cannot fingerprint a body it does not hold: retries are
            // recognised here.
            .streaming()
            .counted_per_address(),
    )
}

async fn permitted(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    guest: &Principal,
    parent: Uuid,
) -> Result<(), Problem> {
    if guest.kind() != PrincipalKind::Link
        || !ctx
            .authz()?
            .check(tx, guest, "submit", &folder_object(parent))
            .await?
    {
        return Err(not_found());
    }
    Ok(())
}

/// The folder a file goes to and the name it gets there.
async fn destination(
    tx: &mut HouseholdTx,
    guest: &Principal,
    parent: Uuid,
    name: Name,
) -> Result<(Chain, Name), Problem> {
    // Locks, like the other 409s here, pass: a retry with the same key must run again.
    crate::dav::locks::check_rest_lock(tx, guest, parent)
        .await
        .map_err(Problem::not_replayable)?;
    let chain = Chain::load(tx, parent)
        .await?
        .filter(|chain| chain.is_live() && chain.node().kind == Kind::Folder)
        .ok_or_else(not_found)?;
    chain.check_room_below(1)?;
    match resolve_name(tx, parent, name.clone(), None, OnConflict::Rename, true).await {
        Ok(Resolved::Free(name)) => return Ok((chain, name)),
        Err(problem) if problem.status() != StatusCode::CONFLICT => return Err(problem),
        _ => {}
    }
    // The numbered names ran out, which must not stop the next guest.
    if let Some(random) = randomly_named(&name)
        && let Ok(Resolved::Free(name)) =
            resolve_name(tx, parent, random, None, OnConflict::Fail, true).await
    {
        return Ok((chain, name));
    }
    Err(Problem::core(CoreProblem::Conflict).not_replayable())
}

/// The key of a quoted `Idempotency-Key` header.
fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, Problem> {
    let Some(value) = headers.get("idempotency-key") else {
        return Ok(None);
    };
    value
        .to_str()
        .ok()
        .and_then(|value| value.strip_prefix('"')?.strip_suffix('"'))
        .filter(|key| (1..=255).contains(&key.len()) && !key.contains(['"', '\\']))
        .map(|key| Some(key.to_owned()))
        .ok_or_else(|| {
            Problem::core(CoreProblem::Validation)
                .with_detail("Idempotency-Key must be one quoted string of 1 to 255 characters")
        })
}

/// An admitted upload. Dropped before it ended, as when the guest goes away, it gives
/// its hold back.
struct Hold {
    ctx: ModuleCtx,
    scope: TxScope,
    link: String,
    id: Uuid,
    renewal: tokio::task::JoinHandle<()>,
    ended: bool,
}

impl Hold {
    fn new(ctx: ModuleCtx, scope: TxScope, link: String, id: Uuid) -> Self {
        let renewal = tokio::spawn({
            let (ctx, scope, link) = (ctx.clone(), scope.clone(), link.clone());
            let every = Duration::from_secs_f64(budget::LEASE_SECONDS / 3.0);
            async move {
                loop {
                    tokio::time::sleep(every).await;
                    // A missed renewal shows when the upload publishes.
                    if let Ok(mut tx) = ctx.begin(&scope).await
                        && budget::renew(&mut tx, &link, id).await.is_ok()
                    {
                        let _ = tx.commit().await;
                    }
                }
            }
        });
        Self {
            ctx,
            scope,
            link,
            id,
            renewal,
            ended: false,
        }
    }

    async fn release(mut self) {
        self.ended = true;
        release(&self.ctx, &self.scope, &self.link, self.id).await;
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.renewal.abort();
        if self.ended {
            return;
        }
        let (ctx, scope, link, id) = (
            self.ctx.clone(),
            self.scope.clone(),
            std::mem::take(&mut self.link),
            self.id,
        );
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { release(&ctx, &scope, &link, id).await });
        }
    }
}

/// Gives a hold back; one that cannot be runs out with its lease.
async fn release(ctx: &ModuleCtx, scope: &TxScope, link: &str, id: Uuid) {
    let released = async {
        let mut tx = ctx.begin(scope).await?;
        budget::release(&mut tx, link, id).await?;
        tx.commit().await?;
        Ok::<_, Problem>(())
    };
    if released.await.is_err() {
        tracing::warn!("a guest upload's hold could not be given back");
    }
}

/// `body`, ended with `TimedOut` when it brings nothing for `stall` or is not done
/// after `longest`.
fn bounded(body: ByteStream, stall: Duration, longest: Duration) -> ByteStream {
    let end = Instant::now() + longest;
    Box::pin(futures_util::stream::unfold(
        Some(body),
        move |body| async move {
            let mut body = body?;
            let by = end.min(Instant::now() + stall);
            match tokio::time::timeout_at(by, body.next()).await {
                Ok(chunk) => chunk.map(|chunk| (chunk, Some(body))),
                Err(_) => Some((Err(std::io::ErrorKind::TimedOut.into()), None)),
            }
        },
    ))
}

/// Why the body stopped, when the reason is not the blob store's.
type Refusal = Arc<Mutex<Option<Problem>>>;

fn interrupted(error: &std::io::Error) -> Problem {
    let (slug, title) = if error.kind() == std::io::ErrorKind::TimedOut {
        ("upload-stalled", "The upload stopped arriving")
    } else {
        ("upload-interrupted", "The upload broke off")
    };
    // Both are about the connection, not the file: the client sends it again.
    Problem::module(crate::MODULE_ID, slug, StatusCode::REQUEST_TIMEOUT, title).not_replayable()
}

/// `body`, holding its bytes against the link before they reach the blob store.
fn metered(
    body: ByteStream,
    ctx: ModuleCtx,
    scope: TxScope,
    link: String,
    id: Uuid,
    held: i64,
    refusal: Refusal,
) -> ByteStream {
    let state = Some((body, ctx, scope, link, 0_i64, held, refusal));
    Box::pin(futures_util::stream::unfold(
        state,
        move |state| async move {
            let (mut body, ctx, scope, link, mut total, mut held, refusal) = state?;
            let chunk = body.next().await?;
            let checked = match chunk {
                Ok(chunk) => {
                    total = total.saturating_add(i64::try_from(chunk.len()).unwrap_or(i64::MAX));
                    if total > held {
                        let grown = async {
                            let mut tx = ctx.begin(&scope).await?;
                            let held = budget::grow(&mut tx, &link, id, total).await?;
                            tx.commit().await?;
                            Ok::<_, Problem>(held)
                        };
                        grown.await.map(|grown| {
                            held = grown;
                            chunk
                        })
                    } else {
                        Ok(chunk)
                    }
                }
                Err(error) => Err(interrupted(&error)),
            };
            match checked {
                Ok(chunk) => Some((
                    Ok(chunk),
                    Some((body, ctx, scope, link, total, held, refusal)),
                )),
                Err(problem) => {
                    *refusal.lock().unwrap_or_else(PoisonError::into_inner) = Some(problem);
                    Some((Err(std::io::ErrorKind::Other.into()), None))
                }
            }
        },
    ))
}

/// Answers a retry of a delivered file: the body is only compared, never stored.
async fn repeat(mut body: ByteStream, delivered: &[u8]) -> Result<(), Problem> {
    let mut hash = blake3::Hasher::new();
    while let Some(chunk) = body.next().await {
        hash.update(&chunk.map_err(|error| interrupted(&error))?);
    }
    if hash.finalize().as_bytes() != delivered {
        return Err(Problem::core(CoreProblem::IdempotencyKeyReused));
    }
    Ok(())
}

/// Stages the body and publishes it as `name`, if the link and the folder still take it.
async fn receive(
    hold: &Hold,
    guest: &Principal,
    parent: Uuid,
    name: Name,
    body: ByteStream,
    declared: i64,
) -> Result<(), Problem> {
    let Hold {
        ctx,
        scope,
        link,
        id: upload,
        ..
    } = hold;
    let refusal = Refusal::default();
    let body = metered(
        body,
        ctx.clone(),
        scope.clone(),
        link.clone(),
        *upload,
        declared,
        Arc::clone(&refusal),
    );
    let (meta, receipt) = ctx
        .blobs()
        .map_err(|e| Problem::internal(&e))?
        .put(scope, body, None, None)
        .await
        .map_err(|error| {
            let refused = refusal
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            refused.unwrap_or_else(|| Problem::from(error))
        })?;

    let mut tx = ctx.begin(scope).await?;
    permitted(ctx, &mut tx, guest, parent).await?;
    if crate::mounts::external(&mut tx, parent).await? {
        return Err(read_only());
    }
    let (chain, name) = destination(&mut tx, guest, parent, name).await?;
    let id = insert_file(ctx, &mut tx, guest, parent, &name, &meta.hash, None).await?;
    let hint = hint(&mut tx, &chain, name.as_str()).await?;
    attach(
        ctx,
        &mut tx,
        guest,
        id,
        &meta.hash,
        Grant::Receipt(&receipt),
        &hint,
        None,
        None,
    )
    .await?;
    let version = content_version(&mut tx, id).await?;
    store_meta(&mut tx, id, &meta, version, None).await?;
    published(ctx, &mut tx, guest, id, Verb::Created).await?;
    // The parent tuple write locks household authorization and clears cached decisions.
    // If revocation won while bytes arrived, roll back the file and tuple together.
    permitted(ctx, &mut tx, guest, parent).await?;
    // After the grant, so that a revoked or expired link answers as one.
    let size = i64::try_from(meta.size).unwrap_or(i64::MAX);
    budget::deliver(&mut tx, link, *upload, size, meta.hash.as_bytes()).await?;
    tx.commit().await?;
    Ok(())
}

async fn submit(
    State(ctx): State<ModuleCtx>,
    Extension(uploads): Extension<Arc<Semaphore>>,
    guest: HouseholdPrincipal,
    Path(parent): Path<Uuid>,
    Query(input): Query<Submission>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, HeaderMap), Problem> {
    take(ctx, uploads, guest, parent, input, headers, body)
        .await
        .map_err(for_a_guest)
}

/// Which storage is full is the household's business, not a guest's.
fn for_a_guest(problem: Problem) -> Problem {
    let full = CoreProblem::InsufficientStorage;
    if problem.type_uri() == full.type_uri() && problem.extensions().contains_key("scope") {
        return Problem::core(full);
    }
    problem
}

async fn take(
    ctx: ModuleCtx,
    uploads: Arc<Semaphore>,
    guest: HouseholdPrincipal,
    parent: Uuid,
    input: Submission,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, HeaderMap), Problem> {
    let scope = TxScope::from_principal(&guest)?;
    let name = Name::parse(&input.name, "/name")?;
    let key = idempotency_key(&headers)?;
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<i64>().ok());
    let link = guest
        .link_id()
        .map(ToString::to_string)
        .ok_or_else(not_found)?;
    let _slot = uploads.try_acquire().map_err(|_| budget::busy(5))?;

    // What would refuse the file later refuses it here, before its bytes are read.
    let mut tx = ctx.begin(&scope).await?;
    permitted(&ctx, &mut tx, &guest, parent).await?;
    if crate::mounts::external(&mut tx, parent).await? {
        return Err(read_only());
    }
    // The folder is locked before the budget row, as a publication and a purge do.
    let room = destination(&mut tx, &guest, parent, name.clone()).await;
    let admission = budget::admit(&mut tx, &link, parent, declared, key.as_deref()).await?;
    // A repeat brings no file, so a folder that takes none still confirms it.
    if admission.delivered.is_none() {
        room?;
    }
    tx.commit().await?;

    let hold = Hold::new(ctx, scope, link, admission.id);
    let body = body
        .into_data_stream()
        .map(|chunk| chunk.map_err(std::io::Error::other));
    let body = bounded(Box::pin(body), STALL, LONGEST);
    let mut answer = HeaderMap::new();
    let received = match &admission.delivered {
        Some(delivered) => {
            answer.insert("idempotency-replayed", HeaderValue::from_static("true"));
            repeat(body, delivered).await
        }
        None => receive(&hold, &guest, parent, name, body, admission.held).await,
    };
    // A delivered file is no longer a hold, so this leaves it alone.
    hold.release().await;
    received.map(|()| (StatusCode::NO_CONTENT, answer))
}

#[cfg(test)]
mod tests {
    use axum::body::Bytes;

    use super::*;

    const CHUNK: Bytes = Bytes::from_static(b"x");

    /// Brings a byte every `every`, then nothing more.
    fn trickle(every: Duration, times: usize) -> ByteStream {
        let chunks = futures_util::stream::iter(0..times).then(move |_| async move {
            tokio::time::sleep(every).await;
            Ok(CHUNK)
        });
        Box::pin(chunks.chain(futures_util::stream::pending()))
    }

    async fn drain(body: ByteStream) -> (usize, Option<std::io::ErrorKind>) {
        let chunks: Vec<_> = body.collect().await;
        let error = chunks
            .iter()
            .find_map(|c| c.as_ref().err().map(std::io::Error::kind));
        (chunks.iter().filter(|c| c.is_ok()).count(), error)
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_body_goes_on_and_a_stalled_or_endless_one_ends() {
        let minute = Duration::from_secs(60);
        // Far past any request timeout, but never silent for a minute.
        let slow = bounded(trickle(minute / 2, 20), minute, minute * 60);
        assert_eq!(drain(slow).await, (20, Some(std::io::ErrorKind::TimedOut)));
        let endless = bounded(trickle(minute / 2, 1000), minute, minute * 5);
        let (read, error) = drain(endless).await;
        assert!((9..=10).contains(&read), "{read}");
        assert_eq!(error, Some(std::io::ErrorKind::TimedOut));
        let complete: ByteStream = Box::pin(futures_util::stream::iter([Ok(CHUNK)]));
        assert_eq!(drain(bounded(complete, minute, minute)).await, (1, None));
    }
}
