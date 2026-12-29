//! What several Files routes share in the API document: schemas read from the types that
//! the routes send and take, and the parts of an operation.

use stube_sdk::openapi::ToSchema;
use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, KnownFormat, ObjectBuilder, Ref, RefOr, Required, Response, Schema,
    SchemaFormat, Type,
};

/// The schema of `T` and of every type inside it.
pub(crate) fn schemas<T: ToSchema>() -> Components {
    let mut named = vec![(T::name().into_owned(), T::schema())];
    T::schemas(&mut named);
    let mut components = Components::new();
    components.schemas.extend(named);
    components
}

/// The schemas of a body `B` and an answer `A`.
pub(crate) fn exchanged<B: ToSchema, A: ToSchema>() -> Components {
    let mut components = schemas::<B>();
    components.schemas.extend(schemas::<A>().schemas);
    components
}

fn json<T: ToSchema>() -> Content {
    Content::new(Some(Ref::from_schema_name(T::name())))
}

/// A required JSON body.
pub(crate) fn body<T: ToSchema>() -> RequestBody {
    RequestBody::builder()
        .required(Some(Required::True))
        .content("application/json", json::<T>())
        .build()
}

/// A JSON answer.
pub(crate) fn answer<T: ToSchema>(description: &str) -> Response {
    Response::builder()
        .description(description)
        .content("application/json", json::<T>())
        .build()
}

/// An answer whose content is bytes.
pub(crate) fn bytes(description: &str, media_type: &str) -> Response {
    let schema = ObjectBuilder::new()
        .schema_type(Type::String)
        .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
        .build();
    Response::builder()
        .description(description)
        .content(media_type, Content::new(Some(Schema::Object(schema))))
        .build()
}

/// `response` with a header.
pub(crate) fn with_header(mut response: Response, name: &str, description: &str) -> Response {
    let mut header = Header::new(text());
    header.description = Some(description.to_owned());
    response.headers.insert(name.to_owned(), header.into());
    response
}

/// An optional query parameter.
pub(crate) fn query(name: &str, description: &str, schema: impl Into<RefOr<Schema>>) -> Parameter {
    parameter(ParameterIn::Query, name, description, schema)
}

/// A query parameter that the route needs.
pub(crate) fn required_query(
    name: &str,
    description: &str,
    schema: impl Into<RefOr<Schema>>,
) -> Parameter {
    let mut parameter = query(name, description, schema);
    parameter.required = Required::True;
    parameter
}

/// An optional request header.
pub(crate) fn request_header(name: &str, description: &str) -> Parameter {
    parameter(ParameterIn::Header, name, description, text())
}

fn parameter(
    location: ParameterIn,
    name: &str,
    description: &str,
    schema: impl Into<RefOr<Schema>>,
) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(location)
        .required(Required::False)
        .description(Some(description))
        .schema(Some(schema))
        .build()
}

fn text() -> Schema {
    Schema::Object(ObjectBuilder::new().schema_type(Type::String).build())
}

/// The `cursor` and `limit` of a listing.
pub(crate) fn paging() -> [Parameter; 2] {
    let limit = ObjectBuilder::new().schema_type(Type::Integer).build();
    [
        query("cursor", "The `next_cursor` of the page before", text()),
        query("limit", "At most 200; 50 without it", Schema::Object(limit)),
    ]
}
