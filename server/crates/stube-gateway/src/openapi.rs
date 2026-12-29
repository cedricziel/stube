//! The `OpenAPI` document (design §13): the core's and every enabled module's REST
//! operations from the route table, with the gateway's conventions written in.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use stube_sdk::contributions::ContributionError;
use stube_sdk::{AuthMethods, CORE_ID, IdempotencyMode};

use crate::scope::required;
use crate::table::{Documented, RouteEntry, RouteTable};

/// The contribution kind composition errors name.
const KIND: &str = "openapi";

/// The security scheme every operation lists its scopes under.
const SCHEME: &str = "oidc";

/// The tag of instance-admin operations (files design D25).
const ADMIN_TAG: &str = "admin";

/// The document's error responses, as `(status, description)`.
const ERRORS: [(&str, &str); 3] = [
    ("401", "Missing or invalid credentials"),
    ("403", "Missing scope or permission"),
    ("429", "Rate limit exceeded"),
];

/// The `OpenAPI` 3.1 document of `table`'s REST routes whose owner is `enabled` (the
/// core's always), with `info.version` set to `version`: pretty JSON with sorted
/// keys and a trailing newline, the same bytes for the same input.
///
/// # Errors
///
/// A component (schema, response, …) that two contributors define with different
/// content, naming both; or an operation without a route or a route without an
/// operation.
pub fn compose(
    table: &RouteTable,
    enabled: impl Fn(&str) -> bool,
    version: &str,
) -> Result<String, Vec<ContributionError>> {
    let routes: Vec<&Documented> = table
        .documented
        .iter()
        .filter(|route| route.owner == CORE_ID || enabled(route.owner))
        .collect();
    let mut components = Components::default();
    let mut errors = Vec::new();
    components.merge(CORE_ID, &core_components(), &mut errors);
    let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    paths
        .entry("/.well-known/stube".to_owned())
        .or_default()
        .insert("get".to_owned(), discovery_operation());
    for route in &routes {
        match (
            serde_json::to_value(&route.components),
            serde_json::to_value(&route.op),
        ) {
            (Ok(own), Ok(Value::Object(op))) => {
                components.merge(route.owner, &own, &mut errors);
                paths.entry(route.path.clone()).or_default().insert(
                    route.method.as_str().to_ascii_lowercase(),
                    operation(route, op),
                );
            }
            _ => errors.push(error(route.owner, &route.path, "is no JSON object")),
        }
    }
    errors.extend(parity(&routes, &paths));
    if !errors.is_empty() {
        return Err(errors);
    }
    let tags: std::collections::BTreeSet<&str> = routes
        .iter()
        .map(|route| {
            if route.instance_admin {
                ADMIN_TAG
            } else {
                route.owner
            }
        })
        .collect();
    let document = json!({
        "openapi": "3.1.0",
        "info": { "title": "Stube", "version": version },
        "servers": [{ "url": "/" }],
        "tags": tags.into_iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(),
        "paths": paths,
        "components": components.into_value(),
    });
    // `serde_json` without `preserve_order` keeps object keys sorted.
    let mut text = serde_json::to_string_pretty(&document)
        .unwrap_or_else(|_| unreachable!("a `Value` always serializes"));
    text.push('\n');
    Ok(text)
}

/// `op` with the route's tag, scopes, idempotency header, problem responses and
/// deprecation.
fn operation(route: &Documented, mut op: Map<String, Value>) -> Value {
    let tag = if route.instance_admin {
        ADMIN_TAG
    } else {
        route.owner
    };
    op.insert("tags".to_owned(), json!([tag]));
    let entry = RouteEntry {
        owner: route.owner,
        meta: route.meta.clone(),
        instance_admin: route.instance_admin,
    };
    let link_form = route.meta.auth == AuthMethods::LinkForm;
    let security = if link_form {
        // The credential is a field of the body, which the operation describes.
        json!([])
    } else {
        json!([{ SCHEME: required(&entry, &route.method) }])
    };
    op.insert("security".to_owned(), security);
    if route.meta.idempotency != IdempotencyMode::None {
        let parameters = op
            .entry("parameters")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(parameters) = parameters {
            parameters.push(json!({
                "name": "Idempotency-Key",
                "in": "header",
                "required": false,
                "description": idempotency_key_description(route.meta.idempotency),
                "schema": { "type": "string" },
            }));
        }
    }
    let unsafe_method = !matches!(
        route.method,
        http::Method::GET | http::Method::HEAD | http::Method::OPTIONS
    );
    let validation = unsafe_method.then_some(("422", "Invalid request"));
    let responses = op
        .entry("responses")
        .or_insert_with(|| Value::Object(Map::new()));
    // The gateway answers every refusal of a link form with an empty 204.
    if let Value::Object(responses) = responses
        && !link_form
    {
        for (status, description) in ERRORS.into_iter().chain(validation) {
            responses
                .entry(status)
                .or_insert_with(|| problem_response(description));
        }
    }
    if route.meta.deprecation.is_some() {
        op.insert("deprecated".to_owned(), Value::Bool(true));
    }
    Value::Object(op)
}

/// The `Idempotency-Key` header's description for a route in `mode`.
const fn idempotency_key_description(mode: IdempotencyMode) -> &'static str {
    match mode {
        IdempotencyMode::ReplayAuthorized => {
            "A retry with the same key (RFC 9651 string, 1 to 255 characters) replays the stored response of an earlier request only while the caller is still authorized; the route rechecks permission and otherwise answers 403 or hides an inaccessible object with 404, without the stored response."
        }
        _ => {
            "Replays the stored response of an earlier request with the same key (RFC 9651 string, 1 to 255 characters)."
        }
    }
}

/// An error response with a problem document.
fn problem_response(description: &str) -> Value {
    json!({
        "description": description,
        "content": {
            "application/problem+json": {
                "schema": { "$ref": "#/components/schemas/Problem" },
            },
        },
    })
}

/// `GET /.well-known/stube`, served outside the route table.
fn discovery_operation() -> Value {
    json!({
        "operationId": "getDiscovery",
        "summary": "The server's discovery document",
        "tags": [CORE_ID],
        "responses": {
            "200": {
                "description": "The discovery document",
                "content": {
                    "application/json": {
                        "schema": { "$ref": "#/components/schemas/Discovery" },
                    },
                },
            },
        },
    })
}

/// The core's components: the problem schema and the security scheme.
fn core_components() -> Value {
    json!({
        "schemas": {
            "Discovery": {
                "type": "object",
                "required": ["name", "version", "modules"],
                "properties": {
                    "name": { "type": "string" },
                    "version": { "type": "string" },
                    "public_url": { "type": ["string", "null"] },
                    "modules": {
                        "type": "array",
                        "items": { "$ref": "#/components/schemas/DiscoveryModule" },
                    },
                    "links": { "type": "object", "additionalProperties": true },
                    "mcp": { "type": "object", "additionalProperties": true },
                    "search": {
                        "type": "object",
                        "properties": {
                            "languages": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": "The languages a household can choose for its search.",
                            },
                            "source_types": {
                                "type": "array",
                                "description": "The `<module>/<type>` kinds registered by instance-enabled modules as search sources; the same for every caller, so per-household enablement stays on the household modules route. Absent means unsupported.",
                                "items": { "type": "string" },
                            },
                        },
                        "additionalProperties": true,
                    },
                },
                "additionalProperties": true,
            },
            "DiscoveryModule": {
                "type": "object",
                "required": ["id", "version"],
                "properties": {
                    "id": { "type": "string" },
                    "version": { "type": "string" },
                    "api": { "type": ["string", "null"] },
                    "protocols": { "type": "array", "items": {} },
                },
                "additionalProperties": true,
            },
            "Problem": {
                "type": "object",
                "description": "An RFC 9457 problem document; extension members vary by type.",
                "required": ["type", "title", "status"],
                "properties": {
                    "type": { "type": "string", "format": "uri-reference" },
                    "title": { "type": "string" },
                    "status": { "type": "integer", "format": "int32" },
                    "detail": { "type": "string" },
                },
                "additionalProperties": true,
            },
        },
        "securitySchemes": {
            SCHEME: {
                "type": "openIdConnect",
                "openIdConnectUrl": "/.well-known/openid-configuration",
            },
        },
    })
}

/// The merged components, each with the contributor that defined it first.
#[derive(Default)]
struct Components(BTreeMap<String, BTreeMap<String, (&'static str, Value)>>);

impl Components {
    /// Adds `owner`'s `components`; a name already taken with other content is an
    /// error naming both owners.
    fn merge(
        &mut self,
        owner: &'static str,
        components: &Value,
        errors: &mut Vec<ContributionError>,
    ) {
        let Value::Object(sections) = components else {
            return;
        };
        for (section, items) in sections {
            let Value::Object(items) = items else {
                continue;
            };
            let merged = self.0.entry(section.clone()).or_default();
            for (name, value) in items {
                match merged.get(name) {
                    Some((first, existing)) if existing != value => {
                        errors.push(ContributionError {
                            modules: vec![*first, owner],
                            kind: KIND,
                            item: format!("{section}/{name}"),
                            reason: "defined twice with different content".to_owned(),
                        });
                    }
                    Some(_) => {}
                    None => {
                        merged.insert(name.clone(), (owner, value.clone()));
                    }
                }
            }
        }
    }

    fn into_value(self) -> Value {
        Value::Object(
            self.0
                .into_iter()
                .map(|(section, items)| {
                    let items = items.into_iter().map(|(name, (_, value))| (name, value));
                    (section, Value::Object(items.collect()))
                })
                .collect(),
        )
    }
}

/// Differences between `routes` and the document's `paths`: each route needs an
/// operation and each operation, except discovery's, a route.
fn parity(
    routes: &[&Documented],
    paths: &BTreeMap<String, Map<String, Value>>,
) -> Vec<ContributionError> {
    let mut errors = Vec::new();
    for route in routes {
        let method = route.method.as_str().to_ascii_lowercase();
        if !paths
            .get(&route.path)
            .is_some_and(|ops| ops.contains_key(&method))
        {
            errors.push(error(route.owner, &route.path, "has no operation"));
        }
    }
    let count: usize = paths.values().map(Map::len).sum();
    if count != routes.len() + 1 {
        errors.push(error(CORE_ID, "paths", "holds operations without a route"));
    }
    errors
}

fn error(owner: &'static str, item: &str, reason: &str) -> ContributionError {
    ContributionError {
        modules: vec![owner],
        kind: KIND,
        item: item.to_owned(),
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests;
