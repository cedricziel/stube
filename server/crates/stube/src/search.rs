//! The core search REST surface and its shared request/response shape.

use std::collections::BTreeMap;

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery};
use axum::http::{Method, StatusCode};
use axum::routing::{get, post, put};
use serde::{Deserialize, Serialize};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::search::{FacetFilter, MAX_LIMIT, SearchMode, SearchPage, SearchQuery};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    Contributions, FieldError, IdempotencyMode, ModuleError, Problem, RouteMeta, RouteSpec,
    ScopeLevel,
};
use uuid::Uuid;

use crate::objects::{self, ResolveRequest, SharedSpaceDto, SummaryDto, SummaryLineDto};
use stube_search::ApiHandle;

const SEARCH_PATH: &str = "/search";
const SETTINGS_PATH: &str = "/search/settings";
const REINDEX_PATH: &str = "/search/reindex";

#[derive(Clone)]
struct Handles {
    search: ApiHandle,
    objects: objects::ApiHandle,
}

/// A search item combines the current object summary with the indexed snippet and rank.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SearchItem {
    /// The object's global ID.
    pub id: String,
    /// The object's type, e.g. `files/file`.
    #[serde(rename = "type")]
    pub type_name: String,
    /// The object's current title.
    pub title: String,
    /// A secondary line, when present.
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
    /// The shared icon name.
    pub icon: String,
    /// The media type, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// The summary's update time.
    pub updated_at: String,
    /// The client route that opens the object.
    pub deep_link: String,
    /// The absolute web URL, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_url: Option<String>,
    /// An untrusted excerpt from the indexed text.
    pub snippet: String,
    /// The visible rank score.
    pub score: f32,
}

impl SearchItem {
    fn new(summary: SummaryDto, snippet: String, score: f32) -> Self {
        Self {
            id: summary.id,
            type_name: summary.type_name,
            title: summary.title,
            subtitle: summary.subtitle,
            in_own_space: summary.in_own_space,
            shared_space: summary.shared_space,
            line: summary.line,
            icon: summary.icon,
            mime: summary.mime,
            updated_at: summary.updated_at,
            deep_link: summary.deep_link,
            web_url: summary.web_url,
            snippet,
            score,
        }
    }
}

/// One requested facet and its visible counts.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SearchFacetCount {
    /// The facet value.
    pub value: String,
    /// The number of visible matching documents.
    pub count: u64,
}

/// Counts for a requested facet key.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SearchFacet {
    /// The facet key.
    pub key: String,
    /// Values sorted by frequency.
    pub values: Vec<SearchFacetCount>,
}

/// One visible search page.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct SearchResponse {
    /// The visible objects in search order.
    pub items: Vec<SearchItem>,
    /// The opaque cursor for the next page, when present.
    pub next_cursor: Option<String>,
    /// Counts for requested facets.
    pub facets: Vec<SearchFacet>,
    /// Whether facet counts cover the complete visible match set.
    pub facets_exact: bool,
    /// Whether the search also compared what photos show with the words. `false` for a search
    /// by words only, also when the photo worker did not answer.
    #[schema(required = false)]
    pub semantic: bool,
}

/// The body of search settings routes.
#[derive(Debug, Deserialize, Serialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchSettings {
    /// A PostgreSQL text-search configuration Stube advertises.
    pub language: String,
}

/// Optional filter for a reindex run.
#[derive(Debug, Default, Deserialize, Serialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchReindexRequest {
    /// One declared `<module>/<type>` to refresh; omitted to refresh all enabled sources.
    #[serde(rename = "type")]
    pub type_name: Option<String>,
}

/// Arguments accepted by both REST and `core_search`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchInput {
    /// Full-text query; omitted or empty browses newest documents.
    pub query: Option<String>,
    /// Repeated REST `type` filters.
    #[serde(rename = "type", default)]
    pub types: Vec<String>,
    /// Facet keys AND-ed together, with values OR-ed per key.
    #[serde(default)]
    pub facet_filters: BTreeMap<String, Vec<String>>,
    /// Facet keys to count.
    #[serde(default)]
    pub facets: Vec<String>,
    /// Retrieval mode.
    pub mode: Option<SearchMode>,
    /// Embedding space for semantic and hybrid queries.
    pub space: Option<String>,
    /// Inclusive lower update-time bound in RFC 3339.
    pub updated_after: Option<String>,
    /// Inclusive upper update-time bound in RFC 3339.
    pub updated_before: Option<String>,
    /// Page size from 1 through 100.
    pub limit: Option<u32>,
    /// Opaque cursor from the preceding response.
    pub cursor: Option<String>,
}

impl SearchInput {
    fn into_query(self) -> Result<SearchQuery, Problem> {
        if self
            .limit
            .is_some_and(|limit| !(1..=MAX_LIMIT).contains(&limit))
        {
            return Err(Problem::validation([FieldError::new(
                "/limit",
                format!("must be between 1 and {MAX_LIMIT}"),
            )]));
        }
        let updated_after = parse_time("/updated_after", self.updated_after)?;
        let updated_before = parse_time("/updated_before", self.updated_before)?;
        let mut query = SearchQuery::new(self.query.unwrap_or_default());
        query.types = self.types;
        query.facet_filters = self
            .facet_filters
            .into_iter()
            .map(|(key, values)| FacetFilter::new(key, values))
            .collect();
        query.facets = self.facets;
        query.mode = self.mode;
        query.space = self.space;
        query.updated_after = updated_after;
        query.updated_before = updated_before;
        query.limit = self.limit;
        query.cursor = self.cursor;
        Ok(query)
    }
}

pub(crate) fn parse_json(value: serde_json::Value) -> Result<SearchQuery, Problem> {
    let input: SearchInput = serde_json::from_value(value)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    input.into_query()
}

fn parse_time(pointer: &str, value: Option<String>) -> Result<Option<OffsetDateTime>, Problem> {
    value
        .map(|value| {
            OffsetDateTime::parse(&value, &Rfc3339).map_err(|_| {
                Problem::validation([FieldError::new(pointer, "must be an RFC 3339 timestamp")])
            })
        })
        .transpose()
}

/// Parses the repeated REST parameters, including `facet.<key>=<value>`.
fn parse_rest_query(raw: Option<&str>) -> Result<SearchQuery, Problem> {
    let mut input = SearchInput::default();
    if let Some(raw) = raw {
        for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            match key.as_ref() {
                "query" => input.query = Some(value.into_owned()),
                "type" => input.types.push(value.into_owned()),
                "facets" => input.facets.extend(
                    value
                        .split(',')
                        .filter(|facet| !facet.is_empty())
                        .map(str::to_owned),
                ),
                "mode" => {
                    input.mode = Some(match value.as_ref() {
                        "lexical" => SearchMode::Lexical,
                        "semantic" => SearchMode::Semantic,
                        "hybrid" => SearchMode::Hybrid,
                        _ => {
                            return Err(Problem::validation([FieldError::new(
                                "/mode",
                                "must be lexical, semantic or hybrid",
                            )]));
                        }
                    });
                }
                "space" => input.space = Some(value.into_owned()),
                "updated_after" => input.updated_after = Some(value.into_owned()),
                "updated_before" => input.updated_before = Some(value.into_owned()),
                "limit" => {
                    input.limit = Some(value.parse().map_err(|_| {
                        Problem::validation([FieldError::new("/limit", "must be an integer")])
                    })?);
                }
                "cursor" => input.cursor = Some(value.into_owned()),
                facet if facet.starts_with("facet.") && facet.len() > "facet.".len() => {
                    input
                        .facet_filters
                        .entry(facet["facet.".len()..].to_owned())
                        .or_default()
                        .push(value.into_owned());
                }
                _ => {
                    return Err(Problem::validation([FieldError::new(
                        format!("/{key}"),
                        "is not a search parameter",
                    )]));
                }
            }
        }
    }
    input.into_query()
}

/// Executes a search and attaches the current summaries for its hits.
pub(crate) async fn execute(
    search: &ApiHandle,
    objects: &objects::ApiHandle,
    principal: &stube_sdk::Principal,
    query: SearchQuery,
) -> Result<SearchResponse, Problem> {
    let page = search.query(principal, query).await?;
    render_response(search, objects, principal, page).await
}

/// Renders a page: hits whose source carries search-only summaries through them, every
/// other hit through its resolver. A summarized hit never falls back to a resolver.
async fn render_response(
    search: &ApiHandle,
    objects: &objects::ApiHandle,
    principal: &stube_sdk::Principal,
    page: SearchPage,
) -> Result<SearchResponse, Problem> {
    let (summarized, resolved): (Vec<_>, Vec<_>) = page
        .items
        .iter()
        .map(|hit| hit.id.clone())
        .partition(|id| search.renders_through_summaries(id));
    let mut summaries = Vec::new();
    if !summarized.is_empty() {
        summaries.extend(
            search
                .search_summaries(principal, &summarized)
                .await?
                .into_iter()
                .map(SummaryDto::from),
        );
    }
    if !resolved.is_empty() {
        let ids = resolved.iter().map(ToString::to_string).collect();
        summaries.extend(
            objects::resolve(objects, principal, &ResolveRequest { ids })
                .await?
                .items,
        );
    }
    let mut summaries: BTreeMap<_, _> = summaries
        .into_iter()
        .map(|summary| (summary.id.clone(), summary))
        .collect();
    let items = page
        .items
        .into_iter()
        .filter_map(|hit| {
            summaries
                .remove(&hit.id.to_string())
                .map(|summary| SearchItem::new(summary, hit.snippet, hit.score))
        })
        .collect();
    Ok(SearchResponse {
        items,
        next_cursor: page.next_cursor,
        facets: page
            .facets
            .into_iter()
            .map(|facet| SearchFacet {
                key: facet.key,
                values: facet
                    .values
                    .into_iter()
                    .map(|value| SearchFacetCount {
                        value: value.value,
                        count: value.count,
                    })
                    .collect(),
            })
            .collect(),
        facets_exact: page.facets_exact,
        semantic: page.semantic,
    })
}

async fn search_route(
    Extension(handles): Extension<Handles>,
    principal: HouseholdPrincipal,
    RawQuery(raw): RawQuery,
) -> Result<Json<SearchResponse>, Problem> {
    let query = parse_rest_query(raw.as_deref())?;
    Ok(Json(
        execute(&handles.search, &handles.objects, &principal, query).await?,
    ))
}

async fn get_settings_route(
    Extension(handles): Extension<Handles>,
    principal: HouseholdPrincipal,
) -> Result<Json<SearchSettings>, Problem> {
    let settings = handles.search.settings(&principal).await?;
    Ok(Json(SearchSettings {
        language: settings.language,
    }))
}

async fn put_settings_route(
    Extension(handles): Extension<Handles>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<SearchSettings>, Problem> {
    let request: SearchSettings = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let settings = handles
        .search
        .put_settings(&principal, &request.language)
        .await?;
    Ok(Json(SearchSettings {
        language: settings.language,
    }))
}

/// `POST /search/reindex`.
async fn start_reindex_route(
    Extension(handles): Extension<Handles>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<(StatusCode, Json<stube_search::ReindexRun>), Problem> {
    let request = if body.is_empty() {
        SearchReindexRequest::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?
    };
    let run = handles
        .search
        .start_reindex(&principal, request.type_name.as_deref())
        .await?;
    Ok((StatusCode::ACCEPTED, Json(run)))
}

/// `GET /search/reindex/{id}`.
async fn reindex_run_route(
    Extension(handles): Extension<Handles>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<Json<stube_search::ReindexRun>, Problem> {
    let id = id
        .parse::<Uuid>()
        .map_err(|_| Problem::core(stube_sdk::CoreProblem::NotFound))?;
    Ok(Json(handles.search.reindex_run(&principal, id).await?))
}

/// Adds search and household-language REST routes to the core contributions.
pub fn contribute(
    search: &ApiHandle,
    objects: &objects::ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handles = Handles {
        search: search.clone(),
        objects: objects.clone(),
    };
    move |contributions| {
        for route in routes(&handles) {
            contributions.add(route);
        }
        Ok(())
    }
}

fn routes(handles: &Handles) -> Vec<RouteSpec> {
    let components = components();
    let mut routes = vec![search_route_spec(handles, components.clone())];
    routes.extend(settings_route_specs(handles, components));
    routes.extend(reindex_route_specs(handles));
    routes
}

fn reindex_route_specs(handles: &Handles) -> Vec<RouteSpec> {
    let mut body = RequestBody::new();
    body.required = Some(Required::False);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "SearchReindexRequest",
        ))))
        .into(),
    );
    let start = OperationBuilder::new()
        .operation_id(Some("startSearchReindex"))
        .tag("search")
        .request_body(Some(body))
        .response(
            "202",
            openapi_response("The queued reindex run", "ReindexRun"),
        )
        .build();
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The reindex run's UUID".to_owned());
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    let status = OperationBuilder::new()
        .operation_id(Some("getSearchReindex"))
        .tag("search")
        .parameter(id)
        .response(
            "200",
            openapi_response("The reindex run status", "ReindexRun"),
        )
        .build();
    let components = components();
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            REINDEX_PATH,
            post(start_reindex_route).layer(Extension(handles.clone())),
            start,
        )
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_scope(ScopeLevel::Write)
                .with_extra_scope("core:admin")
                .with_idempotency(IdempotencyMode::Replay),
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/search/reindex/{id}",
            get(reindex_run_route).layer(Extension(handles.clone())),
            status,
        )
        .with_meta(
            RouteMeta::rest(&Method::GET)
                .with_scope(ScopeLevel::Read)
                .with_extra_scope("core:admin"),
        )
        .with_components(components),
    ]
}

fn search_route_spec(handles: &Handles, components: Components) -> RouteSpec {
    let response = openapi_response("The visible search page", "SearchResponse");
    let search_operation = OperationBuilder::new()
        .operation_id(Some("search"))
        .tag("search")
        .parameter(query_parameter(
            "query",
            "Full-text query; omit to browse",
            false,
        ))
        .parameter(query_parameter(
            "type",
            "Repeatable <module>/<type> filter",
            false,
        ))
        .parameter(query_parameter(
            "facet.<key>",
            "Repeatable facet value filter",
            false,
        ))
        .parameter(query_parameter(
            "facets",
            "Comma-separated facet keys to count",
            false,
        ))
        .parameter(query_parameter(
            "mode",
            "lexical, semantic or hybrid",
            false,
        ))
        .parameter(query_parameter("space", "Embedding space", false))
        .parameter(query_parameter(
            "updated_after",
            "Inclusive RFC 3339 lower bound",
            false,
        ))
        .parameter(query_parameter(
            "updated_before",
            "Inclusive RFC 3339 upper bound",
            false,
        ))
        .parameter(query_parameter("limit", "Page size from 1 to 100", false))
        .parameter(query_parameter(
            "cursor",
            "Opaque cursor from the preceding page",
            false,
        ))
        .response("200", response)
        .build();
    RouteSpec::new(
        1,
        Method::GET,
        SEARCH_PATH,
        get(search_route).layer(Extension(handles.clone())),
        search_operation,
    )
    .with_meta(
        RouteMeta::rest(&Method::GET)
            .with_scope(ScopeLevel::Read)
            .with_extra_scope("core:read"),
    )
    .with_components(components)
}

fn settings_route_specs(handles: &Handles, components: Components) -> Vec<RouteSpec> {
    let settings_response = openapi_response("The household search settings", "SearchSettings");
    let get_settings = OperationBuilder::new()
        .operation_id(Some("getSearchSettings"))
        .tag("search")
        .response("200", settings_response.clone())
        .build();
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("SearchSettings")))).into(),
    );
    let put_settings = OperationBuilder::new()
        .operation_id(Some("putSearchSettings"))
        .tag("search")
        .request_body(Some(body))
        .response("200", settings_response)
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            SETTINGS_PATH,
            get(get_settings_route).layer(Extension(handles.clone())),
            get_settings,
        )
        .with_meta(
            RouteMeta::rest(&Method::GET)
                .with_scope(ScopeLevel::Read)
                .with_extra_scope("core:read"),
        )
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::PUT,
            SETTINGS_PATH,
            put(put_settings_route).layer(Extension(handles.clone())),
            put_settings,
        )
        .with_meta(
            RouteMeta::rest(&Method::PUT)
                .with_scope(ScopeLevel::Write)
                .with_extra_scope("core:admin")
                .with_idempotency(IdempotencyMode::Replay),
        )
        .with_components(components),
    ]
}

fn query_parameter(name: &str, description: &str, required: bool) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Query;
    parameter.required = if required {
        Required::True
    } else {
        Required::False
    };
    parameter.description = Some(description.to_owned());
    parameter.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    parameter
}

fn openapi_response(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(name)))).into(),
    );
    response
}

fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    for (name, schema) in [
        ("SearchItem", SearchItem::schema()),
        ("SharedSpaceDto", SharedSpaceDto::schema()),
        ("SummaryLineDto", SummaryLineDto::schema()),
        ("SearchFacetCount", SearchFacetCount::schema()),
        ("SearchFacet", SearchFacet::schema()),
        ("SearchResponse", SearchResponse::schema()),
        ("SearchSettings", SearchSettings::schema()),
        ("SearchReindexRequest", SearchReindexRequest::schema()),
        ("ReindexRun", stube_search::ReindexRun::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_limit_above_contract_maximum() {
        let problem = parse_rest_query(Some("limit=500")).unwrap_err();
        assert_eq!(serde_json::to_value(problem).unwrap()["status"], 400);
    }

    #[test]
    fn parses_repeated_types_and_facet_values() {
        let query = parse_rest_query(Some(
            "query=invoice&type=files/file&type=photos/photo&facet.year=2024&facet.year=2025",
        ))
        .unwrap();
        assert_eq!(query.types, ["files/file", "photos/photo"]);
        assert_eq!(query.facet_filters.len(), 1);
        assert_eq!(query.facet_filters[0].values, ["2024", "2025"]);
    }
}
