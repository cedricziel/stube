//! Object resolution over REST (core-foundation tasks 19.1 and 19.2, design D15): one
//! call resolves mixed global IDs into the summaries the shell, search, activity and the
//! Files open-with path render, with a single authorization pass.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock, RwLock};

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::http::Method;
use axum::routing::post;
use serde::{Deserialize, Serialize};
use stube_db::{Db, ModuleTxSource};
use stube_identity::household::HouseholdStore;
use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::contributions::AllContributions;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::search::SearchSource;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    AccountId, Contributions, CoreProblem, FieldError, GlobalId, IdempotencyMode, LinePlace,
    ModuleCtx, ModuleError, ObjectResolver, ObjectSummary, Principal, PrincipalKind, Problem,
    RouteMeta, RouteSpec, ScopeLevel, SharedSpace, SummaryLine, TxScope, TxSource,
};

mod tag_subjects;

/// The most IDs one resolve request accepts.
pub const MAX_RESOLVE_IDS: usize = 100;

/// The services the resolve route answers from, filled once the core started.
#[derive(Clone)]
pub struct Api(Arc<Shared>);

struct Shared {
    contributions: Arc<AllContributions>,
    household_modules: Arc<dyn HouseholdModules>,
    authz: Arc<dyn Authz>,
    tx: ModuleTxSource,
    households: HouseholdStore,
    /// The started modules' contexts, by module id. Each resolver runs in its own
    /// module's context, like a content source.
    contexts: RwLock<BTreeMap<&'static str, ModuleCtx>>,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").finish_non_exhaustive()
    }
}

impl Api {
    /// The service over the resolvers in `contributions`; principal checks run in
    /// transactions of `db`.
    #[must_use]
    pub fn new(
        contributions: Arc<AllContributions>,
        household_modules: Arc<dyn HouseholdModules>,
        authz: Arc<dyn Authz>,
        db: Db,
    ) -> Self {
        let households = HouseholdStore::new(db.clone());
        let tx = ModuleTxSource::new(db, stube_sdk::CORE_ID)
            .unwrap_or_else(|_| unreachable!("`m_core` is a valid schema name"));
        Self(Arc::new(Shared {
            contributions,
            household_modules,
            authz,
            tx,
            households,
            contexts: RwLock::new(BTreeMap::new()),
        }))
    }

    /// Makes `ctx` the context its module's resolver runs in.
    pub fn register(&self, ctx: &ModuleCtx) {
        let module = ctx.module_id();
        if self.has_tag_subject(module)
            || self
                .0
                .contributions
                .get::<Box<dyn ObjectResolver>>()
                .any(|(owner, _)| owner == module)
        {
            self.0
                .contexts
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(module, ctx.clone());
        }
    }

    /// The resolver of object type `type_name`, with its module.
    fn resolver(&self, type_name: &str) -> Option<(&'static str, &dyn ObjectResolver)> {
        self.0
            .contributions
            .get::<Box<dyn ObjectResolver>>()
            .find(|(_, resolver)| resolver.object_type() == type_name)
            .map(|(module, resolver)| (module, resolver.as_ref()))
    }

    /// Resolves `ids` for `principal`: items in request order for the objects it may
    /// view, every other ID in `not_found` without distinction.
    ///
    /// # Errors
    ///
    /// `not-ready` before a resolver's module started, and `internal` when a resolver
    /// fails.
    pub async fn resolve(
        &self,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<ResolveResult, Problem> {
        let (items, not_found) = self.resolve_summaries(principal, ids).await?;
        Ok(ResolveResult {
            items: items.into_iter().map(SummaryDto::from).collect(),
            not_found: not_found.iter().map(ToString::to_string).collect(),
        })
    }

    /// [`Api::resolve`] without the transport shape: the summaries of the ids the
    /// caller may view, and every other ID, both in request order. The sharing service
    /// reads it to show and validate objects.
    ///
    /// # Errors
    ///
    /// As [`Api::resolve`].
    pub async fn resolve_summaries(
        &self,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<(Vec<ObjectSummary>, Vec<GlobalId>), Problem> {
        let scope = TxScope::from_principal(principal)?;
        let mut by_type: BTreeMap<String, Vec<GlobalId>> = BTreeMap::new();
        for id in ids {
            by_type
                .entry(format!("{}/{}", id.module(), id.type_name()))
                .or_default()
                .push(id.clone());
        }
        let mut groups = Vec::new();
        for (type_name, group) in &by_type {
            let Some((module, resolver)) = self.resolver(type_name) else {
                continue;
            };
            if !self
                .0
                .household_modules
                .is_enabled(scope.household(), module)
                .await?
            {
                continue;
            }
            groups.push((module, resolver, group.clone()));
        }
        let candidates: Vec<GlobalId> = groups
            .iter()
            .flat_map(|(_, _, group)| group.iter().cloned())
            .collect();
        let visible = self.visible(&scope, principal, "view", &candidates).await?;
        let mut summaries: BTreeMap<GlobalId, ObjectSummary> = BTreeMap::new();
        for (module, resolver, group) in groups {
            let visible_ids: Vec<GlobalId> = group
                .into_iter()
                .filter(|id| visible.contains(id))
                .collect();
            if visible_ids.is_empty() {
                continue;
            }
            let ctx = self
                .0
                .contexts
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(module)
                .cloned()
                .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
            // A module is never asked for more at once than `POST /objects/resolve` takes.
            for ids_at_once in visible_ids.chunks(MAX_RESOLVE_IDS) {
                let asked: BTreeSet<&GlobalId> = ids_at_once.iter().collect();
                match resolver.resolve(&ctx, &scope, ids_at_once).await {
                    Ok(found) => {
                        for summary in found {
                            if accepts(&summary, &asked) {
                                summaries.insert(summary.id.clone(), summary);
                            }
                        }
                    }
                    // A viewable row that no longer exists makes the batch `not-found`; retry
                    // the ids one at a time so the surviving objects still resolve.
                    Err(error) if error.type_uri() == CoreProblem::NotFound.type_uri() => {
                        for id in ids_at_once {
                            let asked = BTreeSet::from([id]);
                            match resolver
                                .resolve(&ctx, &scope, std::slice::from_ref(id))
                                .await
                            {
                                Ok(found) => {
                                    for summary in found {
                                        if accepts(&summary, &asked) {
                                            summaries.insert(summary.id.clone(), summary);
                                        }
                                    }
                                }
                                Err(error)
                                    if error.type_uri() == CoreProblem::NotFound.type_uri() => {}
                                Err(error) => return Err(internal(&error)),
                            }
                        }
                    }
                    Err(error) => return Err(internal(&error)),
                }
            }
        }
        self.name_owners(&scope, principal, &mut summaries).await;
        let mut items = Vec::new();
        let mut not_found = Vec::new();
        for id in ids {
            match summaries.get(id) {
                Some(summary) => items.push(summary.clone()),
                None => not_found.push(id.clone()),
            }
        }
        Ok((items, not_found))
    }

    /// Those of `ids` that `principal` can open, of every type that the core can show, with the
    /// read scope of their module.
    ///
    /// A resolver comes first. Only a type without one is read through the summaries that
    /// `search` has for it. Search checks access before it asks them, so this does too, except
    /// for a type with an audience, whose summaries check it themselves.
    ///
    /// # Errors
    ///
    /// As [`Api::resolve`].
    pub(crate) async fn openable(
        &self,
        search: &stube_search::ApiHandle,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        let in_scope = |id: &&GlobalId| {
            stube_mcp::catalog::satisfies(principal.scopes(), &format!("{}:read", id.module()))
        };
        let ids: Vec<GlobalId> = ids.iter().filter(in_scope).cloned().collect();
        let (mut open, others) = self.resolve_summaries(principal, &ids).await?;
        let scope = TxScope::from_principal(principal)?;
        open.extend(self.unresolved(&scope, principal, &others).await?);
        let mut asked = Vec::new();
        for (module, source) in self.0.contributions.get::<SearchSource>() {
            if source.summaries.is_none() || self.resolver(&source.type_name).is_some() {
                continue;
            }
            let of_type =
                |id: &&GlobalId| format!("{}/{}", id.module(), id.type_name()) == source.type_name;
            let group: Vec<GlobalId> = others.iter().filter(of_type).cloned().collect();
            if group.is_empty()
                || !self
                    .0
                    .household_modules
                    .is_enabled(scope.household(), module)
                    .await?
            {
                continue;
            }
            if source.audience.is_empty() {
                let permission = &source.permission;
                asked.extend(self.visible(&scope, principal, permission, &group).await?);
            } else {
                asked.extend(group);
            }
        }
        for ids_at_once in asked.chunks(MAX_RESOLVE_IDS) {
            open.extend(search.search_summaries(principal, ids_at_once).await?);
        }
        Ok(open)
    }

    /// Adds the owner's name to what lies in somebody else's space, for a person who may see
    /// the names of the household's members. Without it the neutral wording stays: a name is
    /// never a reason to fail the read.
    async fn name_owners(
        &self,
        scope: &TxScope,
        principal: &Principal,
        summaries: &mut BTreeMap<GlobalId, ObjectSummary>,
    ) {
        let owners: BTreeSet<AccountId> = summaries
            .values()
            .filter_map(|summary| summary.shared_space.as_ref()?.owner)
            .collect();
        if owners.is_empty() {
            return;
        }
        let members = match self.member_names(scope, principal, &owners).await {
            Ok(members) => members,
            Err(error) => {
                tracing::warn!(
                    problem = error.type_uri(),
                    "the owners of shared spaces stay unnamed"
                );
                return;
            }
        };
        for summary in summaries.values_mut() {
            let Some(space) = &summary.shared_space else {
                continue;
            };
            let Some(name) = space.owner.and_then(|owner| members.get(&owner)) else {
                continue;
            };
            let named = space.clone().with_owner_name(name);
            *summary = summary.clone().with_shared_space(named);
        }
    }

    /// The names of those `accounts` that are members of the household, if `principal` may
    /// see them. A link's guest never may.
    async fn member_names(
        &self,
        scope: &TxScope,
        principal: &Principal,
        accounts: &BTreeSet<AccountId>,
    ) -> Result<BTreeMap<AccountId, String>, Problem> {
        if principal.kind() == PrincipalKind::Link {
            return Ok(BTreeMap::new());
        }
        let Some(household) = principal.household_id() else {
            return Ok(BTreeMap::new());
        };
        let mut tx = self.0.tx.begin(scope).await?;
        let allowed = self
            .0
            .authz
            .check(
                &mut tx,
                principal,
                "view_members",
                &ObjectRef::new("core/household", household.uuid()),
            )
            .await;
        tx.rollback().await?;
        if !allowed? {
            return Ok(BTreeMap::new());
        }
        let members = self
            .0
            .households
            .members(household)
            .await
            .map_err(|error| Problem::internal(&error))?;
        Ok(members
            .into_iter()
            .filter(|member| accounts.contains(&member.id))
            .map(|member| (member.id, member.display_name))
            .collect())
    }

    /// The ids `principal` may view, with one batch check in the request's household.
    ///
    /// A type without a `view` permission fails the whole request closed (`not-found`
    /// for every id); the startup validator refuses such a resolver, so this only guards
    /// a broken schema.
    async fn visible(
        &self,
        scope: &TxScope,
        principal: &Principal,
        permission: &str,
        ids: &[GlobalId],
    ) -> Result<BTreeSet<GlobalId>, Problem> {
        if ids.is_empty() {
            return Ok(BTreeSet::new());
        }
        let objects: Vec<ObjectRef> = ids.iter().map(ObjectRef::from).collect();
        let mut tx = self.0.tx.begin(scope).await?;
        let answers = match self
            .0
            .authz
            .check_batch(&mut tx, principal, permission, &objects)
            .await
        {
            Ok(answers) => answers,
            // A type without a `view` permission fails the request closed; startup
            // validation refuses such a resolver, so this only guards a broken schema.
            Err(stube_sdk::authz::AuthzError::Undeclared { .. }) => {
                tracing::warn!("a resolver's object type declares no `view` permission");
                tx.rollback().await?;
                return Ok(BTreeSet::new());
            }
            Err(error) => {
                tx.rollback().await?;
                return Err(error.into());
            }
        };
        tx.rollback().await?;
        Ok(ids
            .iter()
            .zip(answers)
            .filter(|(_, shown)| *shown)
            .map(|(id, _)| id.clone())
            .collect())
    }
}

/// Whether a resolver may contribute `summary` for the `asked` ids: it must be one of
/// them, and its `type` must name the summary's own global ID.
fn accepts(summary: &ObjectSummary, asked: &BTreeSet<&GlobalId>) -> bool {
    asked.contains(&summary.id)
        && summary.r#type == format!("{}/{}", summary.id.module(), summary.id.type_name())
}

/// A resolver failure is internal: it says nothing a caller may act on.
fn internal(error: &Problem) -> Problem {
    tracing::error!(problem = error.type_uri(), "object resolver failed");
    Problem::core(CoreProblem::Internal)
}

/// The answer of `POST /objects/resolve`.
#[derive(Debug, Default, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ResolveResult {
    /// The objects the caller may view, in request order.
    pub items: Vec<SummaryDto>,
    /// Every other ID, in request order.
    pub not_found: Vec<String>,
}

/// One resolved object.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SummaryDto {
    /// The object's global ID.
    pub id: String,
    /// Its object type, e.g. `files/file`.
    #[serde(rename = "type")]
    pub type_name: String,
    /// The title to show.
    pub title: String,
    /// A secondary line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// `true` when `subtitle` is a path that starts in the caller's own space, so its first
    /// part can be shown in the caller's language. Absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_own_space: Option<bool>,
    /// Where the object lies, when that is in somebody else's own space; `subtitle` says the
    /// same in English. Absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_space: Option<SharedSpaceDto>,
    /// The parts of `subtitle`, so that a client can say them in the reader's language. Absent
    /// when the module does not send them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<SummaryLineDto>,
    /// An icon name from the shared set.
    pub icon: String,
    /// The media type, when the object has content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// When the object last changed, as RFC 3339.
    pub updated_at: String,
    /// The client route that opens the object.
    pub deep_link: String,
    /// The absolute web URL, when one exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_url: Option<String>,
}

impl From<ObjectSummary> for SummaryDto {
    fn from(summary: ObjectSummary) -> Self {
        Self {
            id: summary.id.to_string(),
            type_name: summary.r#type,
            title: summary.title,
            subtitle: summary.subtitle,
            in_own_space: summary.in_own_space.then_some(true),
            shared_space: summary.shared_space.map(SharedSpaceDto::from),
            line: summary.line.map(SummaryLineDto::from),
            icon: summary.icon,
            mime: summary.mime,
            updated_at: summary.updated_at.format(&Rfc3339).unwrap_or_default(),
            deep_link: summary.deep_link,
            web_url: summary.web_url,
        }
    }
}

/// The own space of somebody else, for a client that names it in the reader's language.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SharedSpaceDto {
    /// The name of whose space it is. Absent when the reader may not see it or nobody owns the
    /// space any more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    /// The folders from the space down to the object.
    pub folders: Vec<String>,
    /// `true` when the object is the whole space, so `title` names it too. Absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub itself: Option<bool>,
}

impl From<SharedSpace> for SharedSpaceDto {
    fn from(space: SharedSpace) -> Self {
        Self {
            owner_name: space.owner_name,
            folders: space.folders,
            itself: space.itself.then_some(true),
        }
    }
}

/// What an English subtitle is made of. Each part is left out when the subtitle does not
/// show it.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SummaryLineDto {
    /// The day, as `2027-01-05`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    /// The time on that day, as `14:00`. A day without a time means all day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// The time zone, where the subtitle names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// What a person wrote, such as a company or a phone number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// The collection that holds the object: `private` for the caller's own one, `household`
    /// for the one of the household, or `named`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The name that a person gave the collection, with `named` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_name: Option<String>,
    /// `true` when the object has no title, so `title` is a word of the server. Absent
    /// otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untitled: Option<bool>,
}

impl From<SummaryLine> for SummaryLineDto {
    fn from(line: SummaryLine) -> Self {
        let (place, place_name) = match line.place {
            Some(LinePlace::Private) => (Some("private"), None),
            Some(LinePlace::Household) => (Some("household"), None),
            Some(LinePlace::Named(name)) => (Some("named"), Some(name)),
            _ => (None, None),
        };
        Self {
            day: line.day,
            time: line.time,
            zone: line.zone,
            about: line.about,
            place: place.map(str::to_owned),
            place_name,
            untitled: line.untitled.then_some(true),
        }
    }
}

/// The handle the core fills once the resolvers exist. Routes are contributed at load
/// time; until the handle is filled they answer `not-ready`.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Api>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, api: Api) {
        let _ = self.0.set(api);
    }

    fn get(&self) -> Result<&Api, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The core part that contributes the resolve route.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for route in routes(&handle) {
            contributions.add(route);
        }
        Ok(())
    }
}

/// The body of `POST /objects/resolve`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolveRequest {
    /// 1 to 100 global IDs of any module.
    pub ids: Vec<String>,
}

/// `POST /objects/resolve`.
///
/// # Errors
///
/// `validation` for zero, more than [`MAX_RESOLVE_IDS`] or malformed IDs, `not-ready`
/// before the core started, and `internal` when a resolver fails.
pub async fn resolve(
    handle: &ApiHandle,
    principal: &Principal,
    request: &ResolveRequest,
) -> Result<ResolveResult, Problem> {
    let ids = parse_ids(&request.ids)?;
    handle.get()?.resolve(principal, &ids).await
}

/// Parses the request's IDs, pointing at the offending element.
fn parse_ids(raw: &[String]) -> Result<Vec<GlobalId>, Problem> {
    if raw.is_empty() || raw.len() > MAX_RESOLVE_IDS {
        return Err(Problem::validation([FieldError::new(
            "/ids",
            format!("give 1 to {MAX_RESOLVE_IDS} ids"),
        )]));
    }
    raw.iter()
        .enumerate()
        .map(|(index, id)| {
            id.parse::<GlobalId>().map_err(|_| {
                Problem::validation([FieldError::new(format!("/ids/{index}"), "not a global id")])
            })
        })
        .collect()
}

/// `POST /objects/resolve`.
async fn resolve_route(
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<ResolveResult>, Problem> {
    let request: ResolveRequest = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    Ok(Json(resolve(&handle, &principal, &request).await?))
}

/// The resolve route.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    let operation = OperationBuilder::new()
        .operation_id(Some("resolveObjects"))
        .tag("objects")
        .request_body(Some(request_body()))
        .response(
            "200",
            described(
                "The summaries and the ids that are not visible",
                "ResolveResult",
            ),
        )
        .build();
    let meta = RouteMeta::rest(&Method::POST)
        .with_scope(ScopeLevel::Read)
        .with_idempotency(IdempotencyMode::None);
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/objects/resolve",
            post(resolve_route).layer(Extension(handle.clone())),
            operation,
        )
        .with_meta(meta)
        .with_components(components()),
    ]
}

/// The documented request body.
fn request_body() -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("ResolveRequest")))).into(),
    );
    body
}

/// A JSON response carrying the schema `name`.
fn described(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(name)))).into(),
    );
    response
}

/// The schemas the operation references.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    for (name, schema) in [
        ("ResolveRequest", ResolveRequest::schema()),
        ("ResolveResult", ResolveResult::schema()),
        ("SummaryDto", SummaryDto::schema()),
        ("SharedSpaceDto", SharedSpaceDto::schema()),
        ("SummaryLineDto", SummaryLineDto::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

#[cfg(test)]
mod tests {
    use super::*;
    use stube_sdk::time::OffsetDateTime;

    fn summary(id: &GlobalId, type_name: &str) -> ObjectSummary {
        ObjectSummary::new(
            id.clone(),
            type_name,
            "Title",
            "file",
            OffsetDateTime::UNIX_EPOCH,
            "/x",
        )
    }

    #[test]
    fn accepts_only_asked_ids_with_a_matching_type() {
        let id = GlobalId::from_parts("notes", "note", uuid::Uuid::now_v7()).unwrap();
        let asked = BTreeSet::from([&id]);

        assert!(accepts(&summary(&id, "notes/note"), &asked));
        // A summary whose type does not name its own ID is dropped.
        assert!(!accepts(&summary(&id, "files/file"), &asked));
        let other = GlobalId::from_parts("notes", "note", uuid::Uuid::now_v7()).unwrap();
        assert!(!accepts(&summary(&other, "notes/note"), &asked));
    }
}
