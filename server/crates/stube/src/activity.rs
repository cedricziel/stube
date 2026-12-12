//! The `ActivityStreams` household feed shared by REST and MCP.

use axum::extract::RawQuery;
use axum::http::Method;
use axum::http::header::{CONTENT_TYPE, HeaderValue};
use axum::response::{IntoResponse, Response as HttpResponse};
use axum::routing::get;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::activity::{ActivityRecord, FeedPage, FeedQuery};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{FieldError, ModuleError, Problem, RouteMeta, RouteSpec, ScopeLevel};
use url::form_urlencoded;

const ACTIVITY_PATH: &str = "/activity";
const AS_CONTEXT: &str = "https://www.w3.org/ns/activitystreams";
const STUBE_CONTEXT: &str = "https://stube.dev/ns#";

#[derive(Clone)]
struct Handles {
    search: stube_search::ApiHandle,
    public_url: String,
}

/// One `ActivityStreams` actor.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ActivityActor {
    /// Global actor ID.
    pub id: String,
    /// `Person` for an account, otherwise `Service`.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Current account name, omitted when unavailable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// One `ActivityStreams` activity entry.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ActivityEntry {
    /// Stable activity or aggregate ID.
    pub id: String,
    /// `ActivityStreams` activity type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Actor.
    pub actor: ActivityActor,
    /// Object, collection, or tombstone.
    pub object: ActivityObject,
    /// Publication time.
    pub published: String,
    /// Destination, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<ActivityObject>,
    /// Origin, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<ActivityObject>,
    /// Oldest time represented by an aggregate.
    #[serde(rename = "startTime", skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
}

/// An `ActivityStreams` object, tombstone, or aggregate collection.
#[derive(Debug, Default, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ActivityObject {
    /// `ActivityStreams` object type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Global object ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Current object title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Current absolute object URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Stube's typed summary for clients.
    #[serde(rename = "stube:summary", skip_serializing_if = "Option::is_none")]
    pub summary: Option<ActivitySummary>,
    /// Number of activities represented by a collection.
    #[serde(rename = "totalItems", skip_serializing_if = "Option::is_none")]
    pub total_items: Option<u32>,
    /// Sampled items in an aggregate collection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ActivityObject>>,
}

/// Typed Stube metadata attached to an `ActivityStreams` object.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ActivitySummary {
    /// Global object ID.
    pub id: String,
    /// Module object type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Current title.
    pub title: String,
    /// Optional secondary line.
    pub subtitle: Option<String>,
    /// Shared icon name.
    pub icon: String,
    /// Optional content media type.
    pub mime: Option<String>,
    /// Last update timestamp.
    pub updated_at: String,
    /// Client route.
    pub deep_link: String,
    /// Absolute web URL, when available.
    pub web_url: Option<String>,
}

/// One `ActivityStreams` collection page.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ActivityPage {
    /// `ActivityStreams` context and Stube extension context.
    #[serde(rename = "@context")]
    pub context: Vec<Value>,
    /// Always `OrderedCollectionPage`.
    #[serde(rename = "type")]
    pub type_name: String,
    /// URL of this page.
    pub id: String,
    /// URL of the whole activity collection.
    #[serde(rename = "partOf")]
    pub part_of: String,
    /// Visible activities, newest first.
    #[serde(rename = "orderedItems")]
    pub ordered_items: Vec<ActivityEntry>,
    /// URL for the next page, when more entries exist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// Opaque cursor for generic client pagination.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Default, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActivityInput {
    object: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
}

impl ActivityInput {
    fn into_query(self) -> Result<FeedQuery, Problem> {
        let object = self
            .object
            .map(|value| {
                value.parse().map_err(|_| {
                    Problem::validation([FieldError::new("/object", "must be a global ID")])
                })
            })
            .transpose()?;
        let mut query = FeedQuery::new();
        if let Some(object) = object {
            query = query.object(object);
        }
        if let Some(limit) = self.limit {
            query = query.limit(limit);
        }
        if let Some(cursor) = self.cursor {
            query = query.cursor(cursor);
        }
        Ok(query)
    }

    fn encoded(&self) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        if let Some(object) = &self.object {
            query.append_pair("object", object);
        }
        if let Some(limit) = self.limit {
            query.append_pair("limit", &limit.to_string());
        }
        if let Some(cursor) = &self.cursor {
            query.append_pair("cursor", cursor);
        }
        query.finish()
    }
}

pub(crate) fn parse_json(value: Value) -> Result<ActivityInput, Problem> {
    serde_json::from_value(value)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

fn parse_rest(raw: Option<&str>) -> Result<ActivityInput, Problem> {
    let mut input = ActivityInput::default();
    if let Some(raw) = raw {
        for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
            match key.as_ref() {
                "object" if input.object.is_none() => input.object = Some(value.into_owned()),
                "limit" if input.limit.is_none() => {
                    input.limit = Some(value.parse().map_err(|_| {
                        Problem::validation([FieldError::new("/limit", "must be an integer")])
                    })?);
                }
                "cursor" if input.cursor.is_none() => input.cursor = Some(value.into_owned()),
                "object" | "limit" | "cursor" => {
                    return Err(Problem::validation([FieldError::new(
                        format!("/{key}"),
                        "must be provided at most once",
                    )]));
                }
                _ => {
                    return Err(Problem::validation([FieldError::new(
                        format!("/{key}"),
                        "is not an activity parameter",
                    )]));
                }
            }
        }
    }
    Ok(input)
}

/// Executes the shared activity feed and renders an `ActivityStreams` page.
pub(crate) async fn execute(
    search: &stube_search::ApiHandle,
    principal: &stube_sdk::Principal,
    input: ActivityInput,
    public_url: &str,
) -> Result<ActivityPage, Problem> {
    let query = input.clone().into_query()?;
    let query_string = input.encoded();
    let collection = format!("{}/api/v1/activity", public_url.trim_end_matches('/'));
    let page_url = if query_string.is_empty() {
        collection.clone()
    } else {
        format!("{collection}?{query_string}")
    };
    let page = search.feed(principal, query).await?;
    render_page(page, page_url, collection, input)
}

fn render_page(
    page: FeedPage,
    page_url: String,
    collection: String,
    input: ActivityInput,
) -> Result<ActivityPage, Problem> {
    let next = page.next_cursor.as_ref().map(|cursor| {
        let mut next_input = input;
        next_input.cursor = Some(cursor.clone());
        let query = next_input.encoded();
        format!("{collection}?{query}")
    });
    let ordered_items = page
        .items
        .iter()
        .map(render_activity)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ActivityPage {
        context: vec![json!(AS_CONTEXT), json!({"stube": STUBE_CONTEXT})],
        type_name: "OrderedCollectionPage".to_owned(),
        id: page_url,
        part_of: collection,
        ordered_items,
        next,
        next_cursor: page.next_cursor,
    })
}

fn render_activity(activity: &ActivityRecord) -> Result<ActivityEntry, Problem> {
    let published = activity
        .published
        .format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))?;
    let actor = ActivityActor {
        id: activity.actor.to_string(),
        type_name: if activity.actor.module() == "core" && activity.actor.type_name() == "account" {
            "Person".to_owned()
        } else {
            "Service".to_owned()
        },
        name: activity.actor_name.clone(),
    };
    let object = if let Some(aggregate) = &activity.aggregate {
        let items = if activity.object_tombstone {
            aggregate.items.iter().map(render_tombstone).collect()
        } else {
            aggregate
                .item_summaries
                .iter()
                .map(render_summary)
                .collect::<Result<_, _>>()?
        };
        ActivityObject {
            type_name: "Collection".to_owned(),
            total_items: Some(aggregate.total_items),
            items: Some(items),
            ..ActivityObject::default()
        }
    } else if activity.object_tombstone {
        render_tombstone(&activity.object)
    } else if let Some(summary) = &activity.object_summary {
        render_summary(summary)?
    } else {
        ActivityObject {
            type_name: "Object".to_owned(),
            id: Some(activity.object.to_string()),
            ..ActivityObject::default()
        }
    };
    let target = activity
        .target_summary
        .as_ref()
        .map(render_summary)
        .transpose()?;
    let origin = activity
        .origin_summary
        .as_ref()
        .map(render_summary)
        .transpose()?;
    let start_time = activity
        .aggregate
        .as_ref()
        .map(|aggregate| aggregate.start_time.format(&Rfc3339))
        .transpose()
        .map_err(|error| Problem::internal(&error))?;
    Ok(ActivityEntry {
        id: format!("urn:uuid:{}", activity.id),
        type_name: activity.kind.as2_name().to_owned(),
        actor,
        object,
        published,
        target,
        origin,
        start_time,
    })
}

/// A deleted object is never resolved: only its ID is known to be safe to show.
fn render_tombstone(id: &stube_sdk::GlobalId) -> ActivityObject {
    ActivityObject {
        type_name: "Tombstone".to_owned(),
        id: Some(id.to_string()),
        ..ActivityObject::default()
    }
}

fn render_summary(summary: &stube_sdk::ObjectSummary) -> Result<ActivityObject, Problem> {
    let updated_at = summary
        .updated_at
        .format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))?;
    Ok(ActivityObject {
        type_name: "Object".to_owned(),
        id: Some(summary.id.to_string()),
        name: Some(summary.title.clone()),
        url: summary.web_url.clone(),
        summary: Some(ActivitySummary {
            id: summary.id.to_string(),
            type_name: summary.r#type.clone(),
            title: summary.title.clone(),
            subtitle: summary.subtitle.clone(),
            icon: summary.icon.clone(),
            mime: summary.mime.clone(),
            updated_at,
            deep_link: summary.deep_link.clone(),
            web_url: summary.web_url.clone(),
        }),
        ..ActivityObject::default()
    })
}

async fn activity_route(
    Extension(handles): Extension<Handles>,
    principal: HouseholdPrincipal,
    RawQuery(raw): RawQuery,
) -> Result<HttpResponse, Problem> {
    let input = parse_rest(raw.as_deref())?;
    let response = execute(&handles.search, &principal, input, &handles.public_url).await?;
    let mut response = Json(response).into_response();
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/activity+json"),
    );
    Ok(response)
}

/// Contributes `GET /activity` to the core.
pub(crate) fn contribute(
    search: &stube_search::ApiHandle,
    public_url: String,
) -> impl Fn(&mut stube_sdk::Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handles = Handles {
        search: search.clone(),
        public_url,
    };
    move |contributions| {
        let mut response = Response::new("The visible ActivityStreams household page");
        response.content.insert(
            "application/activity+json".to_owned(),
            Content::new(Some(RefOr::Ref(Ref::from_schema_name("ActivityPage")))).into(),
        );
        let mut object = Parameter::new("object");
        object.parameter_in = ParameterIn::Query;
        object.required = Required::False;
        object.description = Some("Only activities about a visible global object ID".to_owned());
        object.schema =
            Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
        let mut limit = Parameter::new("limit");
        limit.parameter_in = ParameterIn::Query;
        limit.required = Required::False;
        limit.description = Some("Maximum activities in this page".to_owned());
        limit.schema =
            Some(Schema::Object(ObjectBuilder::new().schema_type(Type::Integer).build()).into());
        let mut cursor = Parameter::new("cursor");
        cursor.parameter_in = ParameterIn::Query;
        cursor.required = Required::False;
        cursor.description = Some("Opaque cursor from the preceding page".to_owned());
        cursor.schema =
            Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
        let operation = OperationBuilder::new()
            .operation_id(Some("activity"))
            .tag("activity")
            .parameter(object)
            .parameter(limit)
            .parameter(cursor)
            .response("200", response)
            .build();
        let mut components = Components::new();
        components
            .schemas
            .insert("ActivityActor".to_owned(), ActivityActor::schema());
        components
            .schemas
            .insert("ActivityEntry".to_owned(), ActivityEntry::schema());
        components
            .schemas
            .insert("ActivityObject".to_owned(), ActivityObject::schema());
        components
            .schemas
            .insert("ActivitySummary".to_owned(), ActivitySummary::schema());
        components
            .schemas
            .insert("ActivityPage".to_owned(), ActivityPage::schema());
        contributions.add(
            RouteSpec::new(
                1,
                Method::GET,
                ACTIVITY_PATH,
                get(activity_route).layer(Extension(handles.clone())),
                operation,
            )
            .with_meta(
                RouteMeta::rest(&Method::GET)
                    .with_scope(ScopeLevel::Read)
                    .with_extra_scope("core:read"),
            )
            .with_components(components),
        );
        Ok(())
    }
}
