//! The request and response shapes of identity's household-admin routes, as the `OpenAPI`
//! document (and so every generated client) must see them: without them a generated
//! client types a list or a one-time secret as `void`.

use stube_sdk::openapi::openapi::content::Content;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{
    AdditionalProperties, Array, ObjectBuilder, Schema, Type,
};
use stube_sdk::openapi::openapi::{RefOr, Required};

/// Adds the documented bodies and responses of the household-admin routes.
pub(super) fn describe(operation: OperationBuilder, method: &str, path: &str) -> OperationBuilder {
    match (method, path) {
        ("GET", "/household/join-rules") => operation.response(
            "200",
            json("The household's rules and trusted providers", rules()),
        ),
        ("POST", "/household/join-rules") => operation
            .request_body(Some(body(rule_request())))
            .response("201", json("The pending rule", rule())),
        ("DELETE", "/household/join-rules/{id}") => operation
            .parameter(path_id())
            .response("204", Response::new("The rule is gone")),
        ("POST", "/household/service-accounts") => operation
            .request_body(Some(body(account_request())))
            .response(
                "201",
                json("The account and its one-time secret", created_account()),
            ),
        ("POST", "/household/service-accounts/{id}/secret") => operation
            .parameter(path_id())
            .response("200", json("The new secret", secret())),
        ("DELETE", "/household/service-accounts/{id}") => operation
            .parameter(path_id())
            .response("204", Response::new("The account is gone")),
        ("GET", "/household/audit/recoveries") => operation.response(
            "200",
            json(
                "The recovery links issued for this household's members",
                recovery_list(),
            ),
        ),
        _ => operation,
    }
}

/// A string schema.
fn text() -> Schema {
    Schema::Object(ObjectBuilder::new().schema_type(Type::String).build())
}

/// An object schema with `properties` and `required`, closed to unknown fields.
fn object(properties: &[(&str, Schema)], required: &[&str]) -> Schema {
    let mut builder = ObjectBuilder::new()
        .schema_type(Type::Object)
        .additional_properties(Some(AdditionalProperties::FreeForm(false)));
    for (name, schema) in properties {
        builder = builder.property(*name, schema.clone());
    }
    for name in required {
        builder = builder.required(*name);
    }
    Schema::Object(builder.build())
}

/// An array of `schema`.
fn array(schema: Schema) -> Schema {
    Schema::Array(Array::new(schema))
}

/// A rule as the API returns it.
fn rule() -> Schema {
    object(
        &[
            ("id", text()),
            ("provider_id", text()),
            ("match_kind", text()),
            ("claim", text()),
            ("value", text()),
            ("role", text()),
            ("status", text()),
        ],
        &["id", "provider_id", "match_kind", "value", "role", "status"],
    )
}

/// The rule-creation body.
fn rule_request() -> Schema {
    object(
        &[
            ("provider_id", text()),
            ("match_kind", text()),
            ("claim", text()),
            ("value", text()),
            ("role", text()),
        ],
        &["provider_id", "match_kind", "value", "role"],
    )
}

/// The join-rule list.
fn rules() -> Schema {
    object(
        &[
            ("items", array(rule())),
            (
                "providers",
                array(object(
                    &[("id", text()), ("display_name", text())],
                    &["id", "display_name"],
                )),
            ),
        ],
        &["items", "providers"],
    )
}

/// The service-account creation body.
fn account_request() -> Schema {
    object(&[("role", text())], &["role"])
}

/// A created service account and its secret.
fn created_account() -> Schema {
    object(
        &[
            ("id", text()),
            ("client_id", text()),
            ("client_secret", text()),
        ],
        &["id", "client_id", "client_secret"],
    )
}

/// A rotated secret.
fn secret() -> Schema {
    object(
        &[("client_id", text()), ("client_secret", text())],
        &["client_id", "client_secret"],
    )
}

/// One recovery-audit entry.
fn recovery() -> Schema {
    let named = || {
        object(
            &[("id", text()), ("display_name", text())],
            &["id", "display_name"],
        )
    };
    object(
        &[
            ("id", text()),
            ("account", named()),
            ("issued_by", named()),
            ("issued_at", text()),
            ("used_at", text()),
        ],
        &["id", "issued_at"],
    )
}

/// The recovery-audit list.
fn recovery_list() -> Schema {
    object(
        &[("items", array(recovery())), ("next_cursor", text())],
        &["items", "next_cursor"],
    )
}

/// A required JSON body carrying `schema`.
fn body(schema: Schema) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::T(schema))).into(),
    );
    body
}

/// A JSON response carrying `schema`.
fn json(description: &str, schema: Schema) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::T(schema))).into(),
    );
    response
}

/// The `{id}` path parameter.
fn path_id() -> Parameter {
    let mut parameter = Parameter::new("id");
    parameter.parameter_in = ParameterIn::Path;
    parameter.schema = Some(text().into());
    parameter
}
