//! An upload link names one destination. Never expose a node, conflict or blob receipt.

use axum::Extension;
use axum::extract::Query;
use serde::Deserialize;
use stube_sdk::{AuthMethods, IdempotencyCompletion, PrincipalKind, ScopeLevel, StoredResponse};

use crate::tree::randomly_named;

use super::{
    Bytes, Chain, CoreProblem, Grant, HouseholdPrincipal, HouseholdTx, Kind, Method, ModuleCtx,
    Name, OnConflict, OperationBuilder, Path, Principal, Problem, Resolved, RouteMeta, RouteSpec,
    State, StatusCode, TxScope, Uuid, Verb, attach, budget, content_version, folder_object, hint,
    insert_file, not_found, post, published, read_only, resolve_name, store_meta,
};
use stube_sdk::openapi::openapi::{
    Content, RefOr, Required,
    path::{Parameter, ParameterIn},
    request_body::RequestBody,
    response::Response as ApiResponse,
    schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type},
};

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
        post(submit),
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

async fn submit(
    State(ctx): State<ModuleCtx>,
    guest: HouseholdPrincipal,
    Path(parent): Path<Uuid>,
    Query(input): Query<Submission>,
    completion: Option<Extension<IdempotencyCompletion>>,
    bytes: Bytes,
) -> Result<StatusCode, Problem> {
    let scope = TxScope::from_principal(&guest)?;
    let name = Name::parse(&input.name, "/name")?;
    let size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    let mut tx = ctx.begin(&scope).await?;
    permitted(&ctx, &mut tx, &guest, parent).await?;
    if crate::mounts::external(&mut tx, parent).await? {
        return Err(read_only());
    }
    // What would refuse the file later refuses it here, before its bytes are stored.
    budget::room(&mut tx, &guest, size).await?;
    destination(&mut tx, &guest, parent, name.clone()).await?;
    tx.commit().await?;

    let body = Box::pin(futures_lite::stream::once(Ok(bytes)));
    let (meta, receipt) = ctx
        .blobs()
        .map_err(|e| Problem::internal(&e))?
        .put(&scope, body, None, None)
        .await
        .map_err(Problem::from)?;

    let mut tx = ctx.begin(&scope).await?;
    let (chain, name) = destination(&mut tx, &guest, parent, name).await?;
    let id = insert_file(&ctx, &mut tx, &guest, parent, &name, &meta.hash, None).await?;
    let hint = hint(&mut tx, &chain, name.as_str()).await?;
    attach(
        &ctx,
        &mut tx,
        &guest,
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
    published(&ctx, &mut tx, &guest, id, Verb::Created).await?;
    let status = StatusCode::NO_CONTENT;
    if let Some(Extension(completion)) = completion {
        completion
            .complete(
                tx.conn(),
                &StoredResponse::from_response(status, &http::HeaderMap::new(), Bytes::new())?,
            )
            .await?;
    }
    // The parent tuple write locks household authorization and clears cached decisions.
    // If revocation won while bytes arrived, roll back the file and tuple together.
    permitted(&ctx, &mut tx, &guest, parent).await?;
    // After the grant, so that a revoked or expired link answers as one.
    budget::take(&mut tx, &guest, size).await?;
    tx.commit().await?;
    Ok(status)
}
