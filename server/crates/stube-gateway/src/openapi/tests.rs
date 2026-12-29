use axum::routing::{any, get, post};
use http::Method;
use serde_json::{Value, json};
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::{Deprecation, IdempotencyMode, ProtocolSpec, RouteMeta, RouteSpec};
use time::macros::datetime;

use super::compose;
use crate::RouteTable;
use crate::testing::{TestModule, contributions};

fn op(id: &str) -> Operation {
    OperationBuilder::new().operation_id(Some(id)).build()
}

fn route(method: Method, path: &'static str, id: &str) -> RouteSpec {
    let handler = if method == Method::POST {
        post(|| async {})
    } else {
        get(|| async {})
    };
    RouteSpec::new(1, method, path, handler, op(id))
}

/// Components with one schema `name` of `schema`.
fn schema(name: &str, schema: &Value) -> Components {
    serde_json::from_value(json!({ "schemas": { name: schema } })).unwrap()
}

fn table(modules: Vec<TestModule>) -> RouteTable {
    RouteTable::build(&contributions(modules).unwrap()).unwrap()
}

/// The document of `modules`, every one enabled.
fn document(modules: Vec<TestModule>) -> Value {
    serde_json::from_str(&compose(&table(modules), |_| true, "1.2.3").unwrap()).unwrap()
}

fn module(
    id: &'static str,
    routes: impl Fn() -> Vec<RouteSpec> + Send + Sync + 'static,
) -> TestModule {
    TestModule::new(id, move |c| {
        for spec in routes() {
            c.add(spec);
        }
    })
}

#[test]
fn module_paths_are_prefixed_and_tagged() {
    let doc = document(vec![module("files", || {
        vec![route(Method::GET, "/folders/{id}", "getFolder")]
    })]);

    let op = &doc["paths"]["/api/files/v1/folders/{id}"]["get"];
    assert_eq!(op["operationId"], "getFolder");
    assert_eq!(op["tags"], json!(["files"]));
    assert_eq!(op["security"], json!([{ "oidc": ["files:read"] }]));
    assert_eq!(doc["tags"], json!([{ "name": "files" }]));
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(doc["info"]["version"], "1.2.3");
    assert_eq!(doc["servers"], json!([{ "url": "/" }]));
    assert!(doc["paths"]["/.well-known/stube"]["get"].is_object());
}

#[test]
fn component_collision_fails_with_both_owner_names() {
    let item = |property: &'static str| {
        move || {
            vec![
                route(Method::GET, "/items", "listItems").with_components(schema(
                    "Item",
                    &json!({ "type": "object", "properties": { property: { "type": "string" } } }),
                )),
            ]
        }
    };
    let table = table(vec![
        module("files", item("name")),
        module("photos", item("title")),
    ]);

    let errors = compose(&table, |_| true, "1.2.3").unwrap_err();

    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    for word in ["Item", "files", "photos"] {
        assert!(
            messages[0].contains(word),
            "{word} missing in {}",
            messages[0]
        );
    }
}

#[test]
fn identical_components_from_two_modules_merge() {
    let item = || {
        vec![
            route(Method::GET, "/items", "listItems")
                .with_components(schema("Item", &json!({ "type": "object" }))),
        ]
    };
    let doc = document(vec![module("files", item), module("photos", item)]);

    assert_eq!(
        doc["components"]["schemas"]["Item"],
        json!({ "type": "object" })
    );
}

#[test]
fn post_operation_has_idempotency_key_scopes_and_problem_responses() {
    let doc = document(vec![module("files", || {
        vec![route(Method::POST, "/folders", "createFolder")]
    })]);

    let op = &doc["paths"]["/api/files/v1/folders"]["post"];
    let header = op["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Idempotency-Key")
        .unwrap();
    assert_eq!(header["in"], "header");
    assert_eq!(op["security"], json!([{ "oidc": ["files:write"] }]));
    for status in ["401", "403", "422", "429"] {
        assert_eq!(
            op["responses"][status]["content"]["application/problem+json"]["schema"]["$ref"],
            "#/components/schemas/Problem",
            "{status}"
        );
    }
    assert!(doc["components"]["schemas"]["Problem"].is_object());
    assert_eq!(
        doc["components"]["securitySchemes"]["oidc"],
        json!({ "type": "openIdConnect", "openIdConnectUrl": "/.well-known/openid-configuration" })
    );
    // A read has neither the header nor a 422.
    let doc = document(vec![module("files", || {
        vec![route(Method::GET, "/folders", "listFolders")]
    })]);
    let op = &doc["paths"]["/api/files/v1/folders"]["get"];
    assert_eq!(op["parameters"], Value::Null);
    assert_eq!(op["responses"]["422"], Value::Null);
}

#[test]
fn a_link_form_route_documents_no_problem_responses() {
    let doc = document(vec![module("files", || {
        vec![
            route(Method::POST, "/files/{id}/link-download", "downloadByForm")
                .with_meta(RouteMeta::link_download()),
        ]
    })]);

    // The gateway turns every refusal into an empty 204, which the route declares itself.
    let responses = &doc["paths"]["/api/files/v1/files/{id}/link-download"]["post"]["responses"];
    for status in ["401", "403", "422", "429"] {
        assert_eq!(responses[status], Value::Null, "{status}");
    }
}

/// The description of the `Idempotency-Key` header on the one POST route of `doc`.
fn key_description(doc: &Value, path: &str) -> String {
    doc["paths"][path]["post"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Idempotency-Key")
        .unwrap()["description"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn replay_authorized_key_description_names_the_authorization_recheck() {
    let doc = document(vec![module("files", || {
        vec![
            route(Method::POST, "/folders", "createFolder"),
            route(Method::POST, "/rescan", "rescan").with_meta(
                RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
        ]
    })]);

    assert_eq!(
        key_description(&doc, "/api/files/v1/folders"),
        "Replays the stored response of an earlier request with the same key (RFC 9651 string, 1 to 255 characters)."
    );
    let authorized = key_description(&doc, "/api/files/v1/rescan");
    assert!(
        authorized.contains("only while the caller is still authorized")
            && authorized.contains("403")
            && authorized.contains("404"),
        "{authorized}"
    );
}

#[test]
fn instance_admin_route_documents_replay_for_mutating_posts() {
    let doc = document(vec![module("files", || {
        vec![
            route(Method::GET, "/mounts", "listMounts").with_instance_admin(),
            route(Method::PUT, "/mounts/{id}", "setMount").with_instance_admin(),
            route(Method::POST, "/mounts/{id}/retry", "retryMount").with_instance_admin(),
        ]
    })]);

    let put = &doc["paths"]["/api/v1/admin/files/mounts/{id}"]["put"];
    assert_eq!(put["tags"], json!(["admin"]));
    assert_eq!(put["security"], json!([{ "oidc": ["instance:admin"] }]));
    assert_eq!(put["parameters"], Value::Null);
    assert_eq!(
        doc["paths"]["/api/v1/admin/files/mounts"]["get"]["tags"],
        json!(["admin"])
    );
    assert!(
        doc["tags"]
            .as_array()
            .unwrap()
            .contains(&json!({"name": "admin"}))
    );
    assert_eq!(doc["components"]["schemas"]["Problem"]["type"], "object");
    let post = &doc["paths"]["/api/v1/admin/files/mounts/{id}/retry"]["post"];
    assert_eq!(post["security"], json!([{ "oidc": ["instance:admin"] }]));
    assert!(
        post["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|parameter| {
                parameter["name"] == "Idempotency-Key" && parameter["in"] == "header"
            })
    );
}

#[test]
fn deprecated_route_is_flagged() {
    let doc = document(vec![module("files", || {
        let deprecation = Deprecation::new(datetime!(2027-01-01 0:00 UTC), None).unwrap();
        vec![
            route(Method::GET, "/old", "getOld")
                .with_meta(RouteMeta::rest(&Method::GET).deprecated(deprecation)),
            route(Method::GET, "/new", "getNew"),
        ]
    })]);

    assert_eq!(doc["paths"]["/api/files/v1/old"]["get"]["deprecated"], true);
    assert_eq!(
        doc["paths"]["/api/files/v1/new"]["get"]["deprecated"],
        Value::Null
    );
}

#[test]
fn protocol_routes_are_not_documented() {
    let table = table(vec![TestModule::new("calendar", |c| {
        c.add(route(Method::GET, "/calendars", "listCalendars"))
            .add(ProtocolSpec::new("/dav/calendar/{*path}", any(|| async {})));
    })]);

    let doc: Value = serde_json::from_str(&compose(&table, |_| true, "1.2.3").unwrap()).unwrap();

    let paths: Vec<&String> = doc["paths"].as_object().unwrap().keys().collect();
    assert_eq!(paths, ["/.well-known/stube", "/api/calendar/v1/calendars"]);
}

#[test]
fn instance_disabled_module_is_omitted_from_served_document() {
    let table = table(vec![
        module("files", || {
            vec![route(Method::GET, "/folders", "listFolders")]
        }),
        module("photos", || {
            vec![
                route(Method::GET, "/albums", "listAlbums")
                    .with_components(schema("Album", &json!({ "type": "object" }))),
            ]
        }),
    ]);

    let doc: Value =
        serde_json::from_str(&compose(&table, |id| id != "photos", "1.2.3").unwrap()).unwrap();

    let paths: Vec<&String> = doc["paths"].as_object().unwrap().keys().collect();
    assert_eq!(paths, ["/.well-known/stube", "/api/files/v1/folders"]);
    assert_eq!(doc["tags"], json!([{ "name": "files" }]));
    assert_eq!(doc["components"]["schemas"]["Album"], Value::Null);
}

#[test]
fn output_is_sorted_pretty_json_with_trailing_newline() {
    let table = table(vec![module("files", || {
        vec![
            route(Method::POST, "/b", "postB"),
            route(Method::GET, "/a", "getA"),
        ]
    })]);

    let text = compose(&table, |_| true, "1.2.3").unwrap();

    assert!(text.ends_with("}\n"));
    assert_eq!(text, compose(&table, |_| true, "1.2.3").unwrap());
    let a = text.find("/api/files/v1/a").unwrap();
    assert!(a < text.find("/api/files/v1/b").unwrap());
}
