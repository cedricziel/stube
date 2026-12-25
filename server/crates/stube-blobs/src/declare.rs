//! `OpenAPI` building blocks the blob routes share: problem responses and the header and
//! path parameters of the upload protocol.

use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{Parameter, ParameterIn};
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Content, Ref, RefOr, Required};

/// A string schema.
pub(crate) fn string_schema() -> RefOr<Schema> {
    Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into()
}

/// A problem response (`application/problem+json`) for `description`.
pub(crate) fn problem_response(description: &str) -> ApiResponse {
    ApiResponse::builder()
        .description(description)
        .content(
            "application/problem+json",
            Content::new(Some(RefOr::Ref(Ref::from_schema_name("Problem")))),
        )
        .build()
}

/// An optional request header parameter.
pub(crate) fn header_parameter(name: &str, description: &str) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Header;
    parameter.required = Required::False;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(string_schema());
    parameter
}

/// A request header parameter the handler cannot do without.
pub(crate) fn required_header_parameter(name: &str, description: &str) -> Parameter {
    let mut parameter = header_parameter(name, description);
    parameter.required = Required::True;
    parameter
}

/// The `upload_id` path parameter of the routes below `/uploads/{upload_id}`.
pub(crate) fn upload_id_parameter() -> Parameter {
    path_parameter(
        "upload_id",
        "The upload's id, the last segment of its `Location`",
    )
}

/// A path parameter.
pub(crate) fn path_parameter(name: &str, description: &str) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Path;
    parameter.required = Required::True;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(string_schema());
    parameter
}

/// A body-less response for `description` that carries `headers` (name and description).
pub(crate) fn response_with_headers(description: &str, headers: &[(&str, &str)]) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    for (name, description) in headers {
        let mut header = Header::new(string_schema());
        header.description = Some((*description).to_owned());
        response.headers.insert((*name).to_owned(), header.into());
    }
    response
}
