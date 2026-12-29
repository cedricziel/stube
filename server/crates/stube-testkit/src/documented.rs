//! Holds answered requests against the `OpenAPI` document of the routes that served them,
//! so a generated client can read what the server sends.

#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a failed check fails the test that made the request"
)]

use http::{HeaderMap, Method, StatusCode};
use serde_json::{Map, Value};
use stube_sdk::RouteSpec;

/// What the document says about the routes of the core or of one module.
#[derive(Debug)]
pub struct Documented {
    routes: Vec<Route>,
    /// The schemas of all routes: one route may name what another one defines.
    schemas: Map<String, Value>,
}

#[derive(Debug)]
struct Route {
    method: Method,
    /// The path below `/api/v1` or `/api/<module>/v1`, such as `/me/tokens/{id}`.
    path: String,
    operation: Value,
}

/// One successful exchange.
#[derive(Debug, Clone, Copy)]
pub struct Exchange<'a> {
    /// The request's method.
    pub method: &'a Method,
    /// The request's path below `/api/v1` or `/api/<module>/v1`; a query is ignored.
    pub path: &'a str,
    /// The request's JSON body, `null` without one.
    pub request: &'a Value,
    /// The answer's status.
    pub status: StatusCode,
    /// The answer's headers.
    pub headers: &'a HeaderMap,
    /// The answer's JSON body, `null` without one.
    pub answer: &'a Value,
}

impl Documented {
    /// The document of `routes`.
    ///
    /// # Panics
    ///
    /// When an operation is not JSON.
    #[must_use]
    pub fn new<'a>(routes: impl IntoIterator<Item = &'a RouteSpec>) -> Self {
        let routes: Vec<_> = routes.into_iter().collect();
        let route = |spec: &RouteSpec| Route {
            method: spec.method.clone(),
            path: format!(
                "{}{}",
                if spec.instance_admin { "/admin" } else { "" },
                spec.path
            ),
            operation: serde_json::to_value(&spec.op).unwrap(),
        };
        let schemas = routes
            .iter()
            .flat_map(|spec| &spec.components.schemas)
            .map(|(name, schema)| (name.clone(), serde_json::to_value(schema).unwrap()))
            .collect();
        Self {
            routes: routes.iter().copied().map(route).collect(),
            schemas,
        }
    }

    /// Checks a successful exchange; a refused one passes.
    ///
    /// # Panics
    ///
    /// When the status, the request, the answer or an `ETag` is not as documented.
    pub fn check(&self, exchange: Exchange<'_>) {
        let Exchange {
            method,
            path,
            status,
            ..
        } = exchange;
        if !status.is_success() {
            return;
        }
        let (_, route) = self
            .routes
            .iter()
            .filter(|route| route.method == method)
            .filter_map(|route| Some((route.matches(path)?, route)))
            .max_by_key(|(literal, _)| *literal)
            .unwrap_or_else(|| panic!("{method} {path} is not among the routes"));
        let answer = &route.operation["responses"][status.as_str()];
        assert!(
            answer.is_object(),
            "{method} {path}: {status} is not documented"
        );
        self.check_body(
            route,
            "the request",
            &route.operation["requestBody"],
            exchange.request,
        );
        self.check_body(route, "the answer", answer, exchange.answer);
        assert!(
            answer["headers"]["ETag"].is_object()
                || !exchange.headers.contains_key(http::header::ETAG),
            "{method} {path}: the ETag is not documented"
        );
    }

    /// Panics unless `body` is what `content` of the document describes.
    fn check_body(&self, route: &Route, what: &str, content: &Value, body: &Value) {
        let schema = &content["content"]["application/json"]["schema"];
        if body.is_null() && schema.is_null() {
            return;
        }
        let route = format!("{} {}", route.method, route.path);
        assert!(
            !schema.is_null(),
            "{route}: {what} is not documented: {body}"
        );
        let schema = self.closed(schema, true);
        let validator = jsonschema::validator_for(&schema).unwrap();
        let errors: Vec<String> = validator
            .iter_errors(body)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(
            errors.is_empty(),
            "{route}: {what} differs from the document: {errors:#?}"
        );
    }

    /// `schema` with every reference put in place. A `sealed` object refuses the fields it
    /// does not name: a client cannot read those. The parts of an `allOf` stay open, because
    /// each names only some of the fields.
    fn closed(&self, schema: &Value, sealed: bool) -> Value {
        let Value::Object(fields) = schema else {
            return schema.clone();
        };
        if let Some(name) = fields.get("$ref").and_then(Value::as_str) {
            let name = name.rsplit('/').next().unwrap_or_default();
            let named = self
                .schemas
                .get(name)
                .unwrap_or_else(|| panic!("no schema is called {name}"));
            return self.closed(named, sealed);
        }
        let all = |value: &Value, sealed| match value {
            Value::Array(parts) => parts.iter().map(|part| self.closed(part, sealed)).collect(),
            other => self.closed(other, sealed),
        };
        let mut closed: Map<String, Value> = fields
            .iter()
            .map(|(key, value)| {
                let value = match key.as_str() {
                    "allOf" => all(value, false),
                    "oneOf" | "anyOf" => all(value, sealed),
                    "items" | "additionalProperties" => self.closed(value, true),
                    "properties" => value
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(name, value)| (name.clone(), self.closed(value, true)))
                        .collect(),
                    _ => value.clone(),
                };
                (key.clone(), value)
            })
            .collect();
        let object = closed.contains_key("properties") || closed.contains_key("allOf");
        if sealed && object && !closed.contains_key("additionalProperties") {
            closed.insert("unevaluatedProperties".to_owned(), Value::Bool(false));
        }
        Value::Object(closed)
    }
}

impl Route {
    /// Whether this route serves `path`, and how many of its segments are literal: a
    /// literal segment wins over a parameter, as in the router.
    fn matches(&self, path: &str) -> Option<usize> {
        let path = path.split('?').next().unwrap_or_default();
        let (own, asked): (Vec<_>, Vec<_>) =
            (self.path.split('/').collect(), path.split('/').collect());
        let same = own.len() == asked.len()
            && own
                .iter()
                .zip(&asked)
                .all(|(a, b)| a.starts_with('{') || a == b);
        same.then(|| own.iter().filter(|part| !part.starts_with('{')).count())
    }
}
