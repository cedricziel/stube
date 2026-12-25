//! `PATCH /shares/{id}`: changes a share that exists (design D12).
//!
//! `POST /shares` grants a role whether or not the subject has a share, so a client that
//! uses it to change a role can bring back a share somebody removed meanwhile. This names
//! the share and the version the client read, and never creates one.

use axum::http::{HeaderMap, header::IF_MATCH};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Content, Required};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    CoreProblem, ETag, FieldError, GlobalId, HouseholdId, IfMatch, ModuleCtx, Principal, Problem,
    TxScope,
};
use uuid::Uuid;

use super::{
    Audience, ShareItem, ShareRow, ShareSubject, audience, described, guard_object_writes,
    is_share, member_role, module_enabled, parse_expiry, parse_share_id, reference, refuse_link,
    share_item, validate_subject,
};
use crate::http::Api;
use crate::{events, write};

/// The body of `PATCH /shares/{id}`. What is left out stays as it is.
#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareUpdate {
    /// The new share role.
    #[serde(default)]
    pub role: Option<String>,
    /// For a share with the household: the new audience.
    #[serde(default)]
    pub audience: Option<Audience>,
    /// When the share ends; `null` makes it permanent.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub expires_at: Expiry,
}

/// What a request says about the expiry.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "Option<String>")]
pub enum Expiry {
    /// Nothing: it stays as it is.
    #[default]
    Keep,
    /// `null`: the share becomes permanent.
    Never,
    /// An RFC 3339 instant.
    At(String),
}

impl From<Option<String>> for Expiry {
    fn from(sent: Option<String>) -> Self {
        sent.map_or(Self::Never, Self::At)
    }
}

/// The operation of `PATCH /shares/{id}`, whose path parameter is `id`.
pub(super) fn operation(id: Parameter) -> Operation {
    let mut if_match = Parameter::new("If-Match");
    if_match.parameter_in = ParameterIn::Header;
    if_match.required = Required::True;
    if_match.description = Some("The `etag` the share was read with".to_owned());
    if_match.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference("ShareUpdate"))).into(),
    );
    let mut etag = Header::new(Schema::Object(
        ObjectBuilder::new().schema_type(Type::String).build(),
    ));
    etag.description = Some("The share's new version, as its `etag`".to_owned());
    let mut changed = described("The changed share", "ShareItem");
    changed.headers.insert("ETag".to_owned(), etag.into());
    OperationBuilder::new()
        .operation_id(Some("updateShare"))
        .tag("shares")
        .parameter(id)
        .parameter(if_match)
        .request_body(Some(body))
        .response("200", changed)
        .build()
}

/// The version of a share: it differs whenever its role, audience or expiry does.
pub(super) fn etag(
    id: Uuid,
    role: &str,
    subject_relation: Option<&str>,
    expires_at: Option<OffsetDateTime>,
) -> ETag {
    // The database keeps microseconds.
    let expires = expires_at.map(|at| at.unix_timestamp_nanos() / 1_000);
    let hash: [u8; 32] =
        Sha256::digest(format!("{id}|{role}|{subject_relation:?}|{expires:?}")).into();
    let (half, _) = hash.split_at(16);
    let number = half
        .iter()
        .fold(0_u128, |number, byte| (number << 8) | u128::from(*byte));
    ETag::new(format!("{number:032x}")).unwrap_or_else(|| unreachable!("hex is a valid entity tag"))
}

impl ShareRow {
    pub(super) fn etag(&self) -> ETag {
        etag(
            self.id,
            &self.relation,
            self.subject_relation.as_deref(),
            self.expires_at,
        )
    }
}

/// Refuses a change without `If-Match`: it could undo one the caller never saw.
///
/// # Errors
///
/// `precondition-failed` when the header is missing, as `PATCH /me` answers.
pub(super) fn require_if_match(headers: &HeaderMap) -> Result<(), Problem> {
    if headers.contains_key(IF_MATCH) {
        return Ok(());
    }
    Err(Problem::core(CoreProblem::PreconditionFailed)
        .with_detail("Changing a share needs If-Match with the share's `etag`"))
}

/// `PATCH /shares/{id}`: changes the share's role, expiry or audience.
///
/// # Errors
///
/// `not-found` for an id that is not a share of an object the caller may see, or a share
/// that is gone; `precondition-failed` when it changed since `if_match` was read;
/// `forbidden` for a share-link principal, or without `share` or the permission the role
/// implies; `conflict` when the audience has a share of its own; `validation` for a
/// malformed role, audience or expiry, or a subject that left; and `internal` when the
/// database fails.
pub async fn update(
    ctx: &ModuleCtx,
    api: &Api,
    principal: &Principal,
    id: &str,
    if_match: &IfMatch,
    change: &ShareUpdate,
) -> Result<ShareItem, Problem> {
    refuse_link(principal)?;
    if change.role.is_none() && change.audience.is_none() && change.expires_at == Expiry::Keep {
        return Err(Problem::validation([FieldError::new(
            "",
            "give `role`, `audience`, `expires_at`, or several",
        )]));
    }
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let id = parse_share_id(id).ok_or_else(not_found)?;
    let scope = TxScope::from_principal(principal)?;
    // The object of a share never changes, so it can be resolved before the lock.
    let mut tx = ctx.begin(&scope).await?;
    let object = stored(&mut tx, api, household, id).await?.key().object;
    tx.commit().await?;
    if !module_enabled(ctx, household, &object).await? {
        return Err(not_found());
    }
    let global = GlobalId::try_from(&object).map_err(|_| not_found())?;
    let summary = api
        .objects()?
        .resolve(principal, std::slice::from_ref(&global))
        .await?
        .into_iter()
        .find(|summary| summary.id == global)
        .ok_or_else(not_found)?;

    let mut tx = ctx.begin(&scope).await?;
    guard_object_writes(&mut tx, &object);
    api.engine()
        .access(&mut tx, principal, "share", &object)
        .await?
        .require()?;
    // From here no other share write of the household runs, so what is read holds.
    write::lock_household(tx.conn(), household).await?;
    let before = stored(&mut tx, api, household, id).await?;
    if_match.check(&before.etag())?;
    let after = changed(&before, household, change)?;
    let role = member_role(api.engine(), &object, &after.key.relation)?;
    if !api
        .engine()
        .check(&mut tx, principal, &role.implies, &object)
        .await?
    {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    validate_subject(&mut tx, household, &sharee(&after.key.subject)?).await?;
    let written = write::update_share(
        &mut tx,
        api.engine().schema(),
        principal,
        id,
        &TupleWrite {
            key: before.key(),
            expires_at: before.expires_at,
        },
        &after,
    )
    .await
    .map_err(|error| match error {
        write::ShareUpdateError::Taken => Problem::core(CoreProblem::Conflict)
            .with_detail("The household has another share for that audience"),
        write::ShareUpdateError::Authz(error) => error.into(),
    })?;
    let row = stored(&mut tx, api, household, id).await?;
    let item = share_item(row, &[(global, summary)].into()).ok_or_else(not_found)??;
    if written {
        let share = events::Share {
            object: object.to_string(),
            subject: item.subject.clone(),
            audience: item.audience,
            role: item.role.clone(),
            expires_at: item.expires_at.clone(),
        };
        events::publish(api.events(), &mut tx, events::SHARE_UPDATED, id, &share).await?;
    }
    tx.commit().await?;
    Ok(item)
}

fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// The share `id`: a share-role tuple whose subject is not a link.
pub(super) async fn stored(
    tx: &mut HouseholdTx,
    api: &Api,
    household: HouseholdId,
    id: Uuid,
) -> Result<ShareRow, Problem> {
    let row: ShareRow = sqlx::query_as(
        "SELECT id, object_type, object_id, relation, subject_type, subject_id, \
                subject_relation, expires_at, created_by, created_at \
           FROM core.authz_tuples WHERE household_id = $1 AND id = $2",
    )
    .bind(household)
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(not_found)?;
    let object = ObjectRef::new(row.object_type.clone(), row.object_id);
    if !is_share(api.engine(), &object, &row.relation) || row.subject_type == "core/link" {
        return Err(not_found());
    }
    Ok(row)
}

/// The tuple `change` makes of `row`.
fn changed(
    row: &ShareRow,
    household: HouseholdId,
    change: &ShareUpdate,
) -> Result<TupleWrite, Problem> {
    let mut key: TupleKey = row.key();
    if let Some(role) = &change.role {
        key.relation.clone_from(role);
    }
    if let Some(wanted) = change.audience {
        if audience(row).is_none() {
            return Err(Problem::validation([FieldError::new(
                "/audience",
                "only a share with the household has an audience",
            )]));
        }
        key.subject = ShareSubject::Household { audience: wanted }.as_ref(household);
    }
    let expires_at = match &change.expires_at {
        Expiry::Keep
            if row
                .expires_at
                .is_some_and(|at| at <= OffsetDateTime::now_utc()) =>
        {
            return Err(Problem::validation([FieldError::new(
                "/expires_at",
                "the share has ended; send a new expiry, or `null`",
            )]));
        }
        Expiry::Keep => row.expires_at,
        Expiry::Never => None,
        Expiry::At(at) => parse_expiry(Some(at))?,
    };
    Ok(TupleWrite { key, expires_at })
}

/// The subject of a stored share, to check that it still belongs to the household.
fn sharee(subject: &SubjectRef) -> Result<ShareSubject, Problem> {
    match subject.type_name.as_str() {
        "core/account" => stube_sdk::AccountId::from_uuid(subject.id)
            .map(ShareSubject::Account)
            .map_err(|error| Problem::internal(&error)),
        "core/group" => Ok(ShareSubject::Group(subject.id)),
        // The audience does not matter here: the household is the caller's.
        _ => Ok(ShareSubject::Household {
            audience: Audience::Members,
        }),
    }
}

#[cfg(test)]
mod tests;
