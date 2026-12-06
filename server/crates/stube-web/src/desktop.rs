//! `GET` and `PUT /api/v1/ui/desktop` (design D8): each person's desktop per
//! household, as the shell saves it: windows with app, route and geometry,
//! their stacking order, the focused window, the dock and the appearance
//! preferences.

use axum::Extension;
use axum::body::Bytes;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderValue, Method};
use serde_json::{Map, Value};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{
    CoreProblem, ETag, FieldError, IfMatch, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec,
    ScopeLevel,
};

use crate::manifest::{ManifestHandle, household_user};

/// The desktop's path under `/api/v1`.
const PATH: &str = "/ui/desktop";

/// The largest desktop state, in bytes.
pub const MAX_BYTES: usize = 64 * 1024;

/// The most windows a desktop keeps.
const MAX_WINDOWS: usize = 24;

/// The longest window route.
const MAX_ROUTE: usize = 2048;

/// The longest window id, app id or pinned app id.
const MAX_ID: usize = 128;

/// The most pinned apps.
const MAX_PINNED: usize = 64;

/// The largest window coordinate or size, in CSS pixels, either way.
const MAX_PX: i64 = 100_000;

const STATES: [&str; 2] = ["normal", "minimized"];
const SNAPS: [&str; 7] = [
    "left",
    "right",
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
    "maximized",
];
const POSITIONS: [&str; 3] = ["bottom", "left", "right"];
const THEMES: [&str; 3] = ["system", "light", "dark"];
const CONTRASTS: [&str; 2] = ["system", "more"];
const MOTIONS: [&str; 2] = ["system", "reduced"];

/// `GET` and `PUT /api/v1/ui/desktop`, served by the services `handle`
/// holds.
#[must_use]
pub fn routes(handle: &ManifestHandle) -> Vec<RouteSpec> {
    let operation = |id: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("web")
            .build()
    };
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(read).layer(Extension(handle.clone())),
            operation("getUiDesktop"),
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::ExtraOnly)),
        // `Replay` idempotency is the default for `PUT`.
        RouteSpec::new(
            1,
            Method::PUT,
            PATH,
            put(replace).layer(Extension(handle.clone())),
            operation("putUiDesktop"),
        )
        .with_meta(
            RouteMeta::rest(&Method::PUT)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_body_limit(MAX_BYTES),
        ),
    ]
}

/// The stored desktop with its version as the `ETag`, or the default one
/// (without a tag), which is not stored.
async fn read(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ManifestHandle>,
    principal: Principal,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let household = household_user(&principal, "core:read")?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let mut tx = services
        .desktops
        .begin(&TxScope::from_principal(&principal)?)
        .await?;
    let stored: Option<(Value, i64)> = sqlx::query_as(
        "SELECT state, version FROM core.web_desktops \
         WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    if let Some((state, version)) = stored {
        return answer(&state, Some(etag(version)?));
    }
    let enabled = ctx.household_modules().enabled_set(household).await?;
    answer(&default_state(&services.build.pinned(&enabled)), None)
}

/// Replaces the desktop when `If-Match` names its version (or is absent);
/// answers the stored state and its new version.
async fn replace(
    Extension(handle): Extension<ManifestHandle>,
    principal: Principal,
    if_match: IfMatch,
    body: Bytes,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let household = household_user(&principal, "core:write")?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let state: Value = serde_json::from_slice(&body)
        .map_err(|_| Problem::validation([FieldError::new("", "must be a JSON object")]))?;
    let errors = validate(&state);
    if !errors.is_empty() {
        return Err(Problem::validation(errors));
    }
    let mut tx = services
        .desktops
        .begin(&TxScope::from_principal(&principal)?)
        .await?;
    let current: Option<i64> = sqlx::query_scalar(
        "SELECT version FROM core.web_desktops \
         WHERE household_id = $1 AND account_id = $2 FOR UPDATE",
    )
    .bind(household)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    match current {
        Some(version) => if_match.check(&etag(version)?)?,
        None => if_match.check_missing()?,
    }
    let version: i64 = sqlx::query_scalar(
        "INSERT INTO core.web_desktops (household_id, account_id, state) VALUES ($1, $2, $3) \
         ON CONFLICT (household_id, account_id) DO UPDATE \
           SET state = EXCLUDED.state, version = web_desktops.version + 1, updated_at = now() \
         RETURNING version",
    )
    .bind(household)
    .bind(account)
    .bind(&state)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| match e.as_database_error() {
        // The stored form outgrew the column's limit: `jsonb` spells it out
        // with spaces, so a body under the limit can still be too large.
        Some(db) if db.is_check_violation() => Problem::core(CoreProblem::PayloadTooLarge),
        _ => Problem::internal(&e),
    })?;
    tx.commit().await?;
    answer(&state, Some(etag(version)?))
}

fn etag(version: i64) -> Result<ETag, Problem> {
    u64::try_from(version)
        .map(ETag::strong)
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

fn answer(state: &Value, etag: Option<ETag>) -> Result<Response, Problem> {
    let body = serde_json::to_vec(state).map_err(|e| Problem::internal(&e))?;
    let headers = [
        (CACHE_CONTROL, HeaderValue::from_static("private, no-cache")),
        (CONTENT_TYPE, HeaderValue::from_static("application/json")),
    ];
    Ok((headers, etag, body).into_response())
}

/// The default desktop: no windows, `pinned` in the dock at the bottom,
/// appearance as the system says.
pub(crate) fn default_state(pinned: &[&str]) -> Value {
    serde_json::json!({
        "v": 1,
        "windows": [],
        "order": [],
        "focused": null,
        "dock": { "pinned": pinned, "position": "bottom" },
        "preferences": { "theme": "system", "contrast": "system", "motion": "system" },
    })
}

/// Checks `state` against the version 1 schema: every violation with its
/// JSON pointer, none when it is valid.
pub(crate) fn validate(state: &Value) -> Vec<FieldError> {
    let mut errors = Vec::new();
    let Some(root) = object(state, "", &mut errors) else {
        return errors;
    };
    let mut fields = Fields::new(root, "", &mut errors);
    if fields.take("v").and_then(Value::as_u64) != Some(1) {
        fields.error("/v", "must be 1");
    }
    match fields.take("windows").map(|w| (w, w.as_array())) {
        Some((_, Some(windows))) if windows.len() > MAX_WINDOWS => {
            fields.error("/windows", format!("at most {MAX_WINDOWS} windows"));
        }
        Some((_, Some(windows))) => {
            for (i, window) in windows.iter().enumerate() {
                validate_window(window, &format!("/windows/{i}"), fields.errors);
            }
        }
        _ => fields.error("/windows", "must be an array"),
    }
    string_list(fields.take("order"), "/order", MAX_WINDOWS, fields.errors);
    match fields.take("focused") {
        Some(Value::Null) => {}
        focused => {
            string(focused, "/focused", MAX_ID, fields.errors);
        }
    }
    if let Some(dock) = object_field(fields.take("dock"), "/dock", fields.errors) {
        let mut dock = Fields::new(dock, "/dock", fields.errors);
        let pinned = dock.take("pinned");
        string_list(pinned, "/dock/pinned", MAX_PINNED, dock.errors);
        let position = dock.take("position");
        choice(position, "/dock/position", &POSITIONS, dock.errors);
        dock.finish();
    }
    if let Some(preferences) =
        object_field(fields.take("preferences"), "/preferences", fields.errors)
    {
        let mut preferences = Fields::new(preferences, "/preferences", fields.errors);
        for (key, allowed) in [
            ("theme", &THEMES[..]),
            ("contrast", &CONTRASTS[..]),
            ("motion", &MOTIONS[..]),
        ] {
            let value = preferences.take(key);
            choice(
                value,
                &format!("/preferences/{key}"),
                allowed,
                preferences.errors,
            );
        }
        preferences.finish();
    }
    fields.finish();
    errors
}

fn validate_window(window: &Value, at: &str, errors: &mut Vec<FieldError>) {
    let Some(window) = object(window, at, errors) else {
        return;
    };
    let mut fields = Fields::new(window, at, errors);
    let id = fields.take("id");
    string(id, &format!("{at}/id"), MAX_ID, fields.errors);
    let app = fields.take("app");
    string(app, &format!("{at}/app"), MAX_ID, fields.errors);
    let route = fields.take("route");
    if let Some(route) = string(route, &format!("{at}/route"), MAX_ROUTE, fields.errors)
        && !route.starts_with('/')
    {
        fields.error(&format!("{at}/route"), "must start with /");
    }
    for (key, min) in [("x", -MAX_PX), ("y", -MAX_PX), ("w", 0), ("h", 0)] {
        let value = fields.take(key).and_then(Value::as_i64);
        if !value.is_some_and(|v| (min..=MAX_PX).contains(&v)) {
            fields.error(
                &format!("{at}/{key}"),
                format!("must be an integer from {min} to {MAX_PX}"),
            );
        }
    }
    let state = fields.take("state");
    choice(state, &format!("{at}/state"), &STATES, fields.errors);
    match fields.take("snap") {
        Some(Value::Null) => {}
        snap => choice(snap, &format!("{at}/snap"), &SNAPS, fields.errors),
    }
    fields.finish();
}

/// An object's members, taken one by one; [`Fields::finish`] reports the
/// rest as unknown.
struct Fields<'a, 'e> {
    members: Map<String, Value>,
    at: &'a str,
    errors: &'e mut Vec<FieldError>,
    source: &'a Map<String, Value>,
}

impl<'a, 'e> Fields<'a, 'e> {
    fn new(source: &'a Map<String, Value>, at: &'a str, errors: &'e mut Vec<FieldError>) -> Self {
        Self {
            members: source.clone(),
            at,
            errors,
            source,
        }
    }

    fn take(&mut self, key: &str) -> Option<&'a Value> {
        self.members.remove(key);
        self.source.get(key)
    }

    fn error(&mut self, pointer: &str, detail: impl Into<String>) {
        self.errors.push(FieldError::new(pointer, detail));
    }

    fn finish(self) {
        for key in self.members.keys() {
            self.errors.push(FieldError::new(
                format!("{}/{}", self.at, escape(key)),
                "is not a known field",
            ));
        }
    }
}

/// `key` as a JSON pointer token (RFC 6901).
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn object<'a>(
    value: &'a Value,
    at: &str,
    errors: &mut Vec<FieldError>,
) -> Option<&'a Map<String, Value>> {
    let object = value.as_object();
    if object.is_none() {
        errors.push(FieldError::new(at, "must be an object"));
    }
    object
}

fn object_field<'a>(
    value: Option<&'a Value>,
    at: &str,
    errors: &mut Vec<FieldError>,
) -> Option<&'a Map<String, Value>> {
    let Some(value) = value else {
        errors.push(FieldError::new(at, "is required"));
        return None;
    };
    object(value, at, errors)
}

/// `value` when it is a string of 1 to `max` characters.
fn string<'a>(
    value: Option<&'a Value>,
    at: &str,
    max: usize,
    errors: &mut Vec<FieldError>,
) -> Option<&'a str> {
    let text = value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.chars().count() <= max);
    if text.is_none() {
        errors.push(FieldError::new(
            at,
            format!("must be a string of 1 to {max} characters"),
        ));
    }
    text
}

fn string_list(value: Option<&Value>, at: &str, max: usize, errors: &mut Vec<FieldError>) {
    match value.and_then(Value::as_array) {
        Some(items) if items.len() > max => {
            errors.push(FieldError::new(at, format!("at most {max} items")));
        }
        Some(items) => {
            for (i, item) in items.iter().enumerate() {
                string(Some(item), &format!("{at}/{i}"), MAX_ID, errors);
            }
        }
        None => errors.push(FieldError::new(at, "must be an array")),
    }
}

fn choice(value: Option<&Value>, at: &str, allowed: &[&str], errors: &mut Vec<FieldError>) {
    if !value
        .and_then(Value::as_str)
        .is_some_and(|v| allowed.contains(&v))
    {
        errors.push(FieldError::new(
            at,
            format!("must be one of {}", allowed.join(", ")),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(i: usize) -> Value {
        serde_json::json!({
            "id": format!("w_{i}"),
            "app": "files",
            "route": "/files/folder/stube:files:folder:01J",
            "x": 40, "y": 32, "w": 880, "h": 600,
            "state": "normal",
            "snap": null,
        })
    }

    fn state(windows: usize) -> Value {
        let mut state = default_state(&["files", "photos"]);
        state["windows"] = (0..windows).map(window).collect();
        state["order"] = (0..windows.min(MAX_WINDOWS))
            .map(|i| Value::from(format!("w_{i}")))
            .collect();
        state["focused"] = "w_0".into();
        state
    }

    fn assert_valid(state: &Value) {
        assert_eq!(pointers(&validate(state)), Vec::<&str>::new());
    }

    fn pointers(errors: &[FieldError]) -> Vec<&str> {
        errors.iter().map(|e| e.pointer.as_str()).collect()
    }

    #[test]
    fn accepts_the_design_example_and_the_default() {
        assert_valid(&state(24));
        assert_valid(&default_state(&[]));
        let mut snapped = state(1);
        snapped["windows"][0]["snap"] = "top-left".into();
        snapped["windows"][0]["state"] = "minimized".into();
        snapped["windows"][0]["x"] = (-20).into();
        snapped["dock"]["position"] = "left".into();
        snapped["preferences"] =
            serde_json::json!({"theme": "dark", "contrast": "more", "motion": "reduced"});
        assert_valid(&snapped);
    }

    #[test]
    fn rejects_25_windows_with_pointer() {
        let errors = validate(&state(25));
        assert_eq!(pointers(&errors), ["/windows"], "{errors:?}");
    }

    #[test]
    fn rejects_route_over_2048_chars() {
        let mut long = state(2);
        long["windows"][1]["route"] = format!("/{}", "a".repeat(2048)).into();
        assert_eq!(pointers(&validate(&long)), ["/windows/1/route"]);
        long["windows"][1]["route"] = format!("/{}", "a".repeat(2047)).into();
        assert_valid(&long);
    }

    #[test]
    fn names_each_invalid_field() {
        let mut bad = state(1);
        bad["v"] = 2.into();
        bad["windows"][0]["w"] = 1.5.into();
        bad["windows"][0]["snap"] = "center".into();
        bad["windows"][0]["extra"] = true.into();
        bad["dock"]["position"] = "top".into();
        bad["preferences"]["theme"] = "neon".into();
        bad["focused"] = 3.into();
        bad["x/y"] = 1.into();
        let errors = validate(&bad);
        let mut found = pointers(&errors);
        found.sort_unstable();
        assert_eq!(
            found,
            [
                "/dock/position",
                "/focused",
                "/preferences/theme",
                "/v",
                "/windows/0/extra",
                "/windows/0/snap",
                "/windows/0/w",
                "/x~1y",
            ]
        );
        assert_eq!(pointers(&validate(&Value::from("x"))), [""]);
        let mut missing = state(0);
        missing.as_object_mut().unwrap().remove("dock");
        assert_eq!(pointers(&validate(&missing)), ["/dock"]);
    }
}
