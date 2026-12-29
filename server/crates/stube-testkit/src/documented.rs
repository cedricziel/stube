//! Holds answered requests against the `OpenAPI` document of the routes that served them,
//! so a generated client can read what the server sends.

#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a failed check fails the test that made the request"
)]

use http::{HeaderMap, Method, StatusCode};
use serde_json::Value;
use stube_sdk::RouteSpec;

/// What the document says about a set of core routes.
#[derive(Debug)]
pub struct Documented(Vec<Route>);

#[derive(Debug)]
struct Route {
    method: Method,
    /// The path below `/api/v1`, such as `/me/tokens/{id}`.
    path: String,
    operation: Value,
    components: Value,
}

/// One successful exchange.
#[derive(Debug, Clone, Copy)]
pub struct Exchange<'a> {
    /// The request's method.
    pub method: &'a Method,
    /// The request's path below `/api/v1`; a query is ignored.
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
    pub fn new(routes: &[RouteSpec]) -> Self {
        let route = |spec: &RouteSpec| Route {
            method: spec.method.clone(),
            path: format!(
                "{}{}",
                if spec.instance_admin { "/admin" } else { "" },
                spec.path
            ),
            operation: serde_json::to_value(&spec.op).unwrap(),
            components: serde_json::to_value(&spec.components).unwrap(),
        };
        Self(routes.iter().map(route).collect())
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
            .0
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
        route.check_body(
            "the request",
            &route.operation["requestBody"],
            exchange.request,
        );
        route.check_body("the answer", answer, exchange.answer);
        assert!(
            answer["headers"]["ETag"].is_object()
                || !exchange.headers.contains_key(http::header::ETAG),
            "{method} {path}: the ETag is not documented"
        );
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

    /// Panics unless `body` is what `content` of the document describes.
    fn check_body(&self, what: &str, content: &Value, body: &Value) {
        let schema = &content["content"]["application/json"]["schema"];
        if body.is_null() && schema.is_null() {
            return;
        }
        let route = format!("{} {}", self.method, self.path);
        assert!(
            !schema.is_null(),
            "{route}: {what} is not documented: {body}"
        );
        let mut schema = schema.clone();
        schema["components"] = self.components.clone();
        refuse_other_fields(&mut schema);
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
}

/// Refuses the fields an object's schema does not name: a client cannot read those.
fn refuse_other_fields(schema: &mut Value) {
    match schema {
        Value::Object(fields) => {
            if fields.get("properties").is_some_and(Value::is_object) {
                fields
                    .entry("additionalProperties")
                    .or_insert(Value::Bool(false));
            }
            fields.values_mut().for_each(refuse_other_fields);
        }
        Value::Array(items) => items.iter_mut().for_each(refuse_other_fields),
        _ => {}
    }
}
