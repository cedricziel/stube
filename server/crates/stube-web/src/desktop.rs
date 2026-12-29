//! `GET` and `PUT /api/v1/ui/desktop` (design D8): each person's desktop per
//! household, as the shell saves it: windows with app, route and geometry,
//! their stacking order, the focused window, the dock and the appearance
//! preferences.

use axum::Extension;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use http::header::CACHE_CONTROL;
use http::{HeaderName, HeaderValue, Method, StatusCode};
use serde_json::{Map, Value};
use stube_db::ModuleTxSource;
use stube_sdk::http::Json;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBodyBuilder;
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::openapi::openapi::schema::{
    ArrayBuilder, ObjectBuilder, OneOfBuilder, Schema, SchemaType, Type,
};
use stube_sdk::openapi::openapi::{Components, Content, Ref, RefOr, Required};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{
    AccountId, CoreProblem, ETag, FieldError, HouseholdId, IfMatch, ModuleCtx, Principal, Problem,
    RouteMeta, RouteSpec, ScopeLevel,
};

use crate::manifest::{ManifestHandle, ManifestServices, household_user, versioned};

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

/// The most violations a response lists.
const MAX_ERRORS: usize = 50;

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
    let operation = |id: &str| OperationBuilder::new().operation_id(Some(id)).tag("web");
    let content = || Content::new(Some(Ref::from_schema_name("UiDesktop")));
    let mut if_match = Parameter::new("If-Match");
    if_match.parameter_in = ParameterIn::Header;
    if_match.required = Required::False;
    if_match.description =
        Some("The `ETag` of the desktop to replace; without it any version is replaced".to_owned());
    if_match.schema = Some(
        ObjectBuilder::new()
            .schema_type(Type::String)
            .build()
            .into(),
    );
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            PATH,
            get(read).layer(Extension(handle.clone())),
            operation("getUiDesktop")
                .response(
                    "200",
                    versioned(
                        ApiResponse::builder()
                            .description(
                                "The caller's desktop; the default one, not stored yet, has no `ETag`",
                            )
                            .content("application/json", content())
                            .build(),
                    ),
                )
                .build(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::ExtraOnly)),
        // `Replay` idempotency is the default for `PUT`.
        RouteSpec::new(
            1,
            Method::PUT,
            PATH,
            put(replace).layer(Extension(handle.clone())),
            operation("putUiDesktop")
                .parameter(if_match)
                .request_body(Some(
                    RequestBodyBuilder::new()
                        .content("application/json", content())
                        .required(Some(Required::True))
                        .build(),
                ))
                .response("204", versioned(ApiResponse::new("The desktop is stored")))
                .build(),
        )
        .with_components(components())
        .with_meta(
            RouteMeta::rest(&Method::PUT)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_body_limit(MAX_BYTES),
        ),
    ]
}

/// The `OpenAPI` components of the desktop: the shape [`validate`] accepts.
fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        (
            "UiDesktop",
            object([
                ("v", integer(1, 1)),
                ("windows", array_of(reference("UiDesktopWindow"))),
                ("order", array_of(text())),
                ("focused", nullable_text()),
                ("dock", reference("UiDesktopDock")),
                ("preferences", reference("UiDesktopPreferences")),
            ]),
        ),
        (
            "UiDesktopWindow",
            object([
                ("id", text()),
                ("app", text()),
                ("route", text()),
                ("x", integer(-MAX_PX, MAX_PX)),
                ("y", integer(-MAX_PX, MAX_PX)),
                ("w", integer(0, MAX_PX)),
                ("h", integer(0, MAX_PX)),
                ("state", reference("UiDesktopWindowState")),
                (
                    "snap",
                    OneOfBuilder::new()
                        .item(ObjectBuilder::new().schema_type(Type::Null))
                        .item(reference("UiDesktopSnap"))
                        .into(),
                ),
            ]),
        ),
        (
            "UiDesktopDock",
            object([
                ("pinned", array_of(text())),
                ("position", reference("UiDesktopDockPosition")),
            ]),
        ),
        (
            "UiDesktopPreferences",
            object([
                ("theme", reference("UiDesktopTheme")),
                ("contrast", reference("UiDesktopContrast")),
                ("motion", reference("UiDesktopMotion")),
            ]),
        ),
        ("UiDesktopWindowState", one_of(&STATES)),
        ("UiDesktopSnap", one_of(&SNAPS)),
        ("UiDesktopDockPosition", one_of(&POSITIONS)),
        ("UiDesktopTheme", one_of(&THEMES)),
        ("UiDesktopContrast", one_of(&CONTRASTS)),
        ("UiDesktopMotion", one_of(&MOTIONS)),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// An object that has each of `members`.
fn object<const N: usize>(members: [(&str, RefOr<Schema>); N]) -> RefOr<Schema> {
    members
        .into_iter()
        .fold(ObjectBuilder::new(), |object, (name, schema)| {
            object.property(name, schema).required(name)
        })
        .into()
}

fn array_of(item: RefOr<Schema>) -> RefOr<Schema> {
    ArrayBuilder::new().items(item).into()
}

fn text() -> RefOr<Schema> {
    ObjectBuilder::new().schema_type(Type::String).into()
}

fn one_of(allowed: &[&str]) -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some(allowed.iter().copied()))
        .into()
}

fn nullable_text() -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(SchemaType::from_iter([Type::String, Type::Null]))
        .into()
}

fn reference(name: &str) -> RefOr<Schema> {
    Ref::from_schema_name(name).into()
}

fn integer(min: i64, max: i64) -> RefOr<Schema> {
    ObjectBuilder::new()
        .schema_type(Type::Integer)
        .minimum(Some(min))
        .maximum(Some(max))
        .into()
}

/// The stored desktop with its version as the `ETag`, or the default one
/// (without a tag), which is not stored.
async fn read(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ManifestHandle>,
    principal: Principal,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let (household, account) = caller(&principal, "core:read")?;
    let mut tx = desktops(services)?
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
    let (state, etag) = if let Some((state, version)) = stored {
        (state, Some(etag(version)?))
    } else {
        let enabled = ctx.household_modules().enabled_set(household).await?;
        (default_state(&services.build.pinned(&enabled)), None)
    };

    Ok((PRIVATE, etag, Json(state)).into_response())
}

/// Replaces the desktop when `If-Match` names its version (or is absent);
/// answers `204` with the new version as the `ETag`.
async fn replace(
    Extension(handle): Extension<ManifestHandle>,
    principal: Principal,
    if_match: IfMatch,
    Json(state): Json<Value>,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let (household, account) = caller(&principal, "core:write")?;
    let errors = validate(&state);
    if !errors.is_empty() {
        return Err(Problem::validation(errors));
    }
    let mut tx = desktops(services)?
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
        "INSERT INTO core.web_desktops (household_id, account_id, state, version) \
         VALUES ($1, $2, $3, core.next_version(0)) \
         ON CONFLICT (household_id, account_id) DO UPDATE \
           SET state = EXCLUDED.state, version = core.next_version(web_desktops.version), \
               updated_at = now() \
         RETURNING version",
    )
    .bind(household)
    .bind(account)
    .bind(&state)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    Ok((StatusCode::NO_CONTENT, etag(version)?, ()).into_response())
}

fn desktops(services: &ManifestServices) -> Result<&ModuleTxSource, Problem> {
    services
        .desktops
        .as_ref()
        .ok_or_else(|| Problem::core(CoreProblem::Internal))
}

/// The household and account of a person signed in to one with `scope`.
fn caller(principal: &Principal, scope: &'static str) -> Result<(HouseholdId, AccountId), Problem> {
    let household = household_user(principal, scope)?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    Ok((household, account))
}

fn etag(version: i64) -> Result<ETag, Problem> {
    u64::try_from(version)
        .map(ETag::strong)
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// Each browser revalidates the desktop it cached.
const PRIVATE: [(HeaderName, HeaderValue); 1] =
    [(CACHE_CONTROL, HeaderValue::from_static("private, no-cache"))];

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
    let e = &mut errors;
    let Some(mut root) = Fields::of(Some(state), "", e) else {
        return errors;
    };
    if root.take("v").and_then(Value::as_u64) != Some(1) {
        e.push(FieldError::new("/v", "must be 1"));
    }
    array(
        root.take("windows"),
        "/windows",
        MAX_WINDOWS,
        e,
        validate_window,
    );
    array(root.take("order"), "/order", MAX_WINDOWS, e, id);
    if let Some(focused) = nullable(root.take("focused"), "/focused", e) {
        id(focused, "/focused", e);
    }
    if let Some(mut dock) = Fields::of(root.take("dock"), "/dock", e) {
        array(dock.take("pinned"), "/dock/pinned", MAX_PINNED, e, id);
        choice(dock.take("position"), "/dock/position", &POSITIONS, e);
        dock.finish(e);
    }
    if let Some(mut preferences) = Fields::of(root.take("preferences"), "/preferences", e) {
        choice(preferences.take("theme"), "/preferences/theme", &THEMES, e);
        choice(
            preferences.take("contrast"),
            "/preferences/contrast",
            &CONTRASTS,
            e,
        );
        choice(
            preferences.take("motion"),
            "/preferences/motion",
            &MOTIONS,
            e,
        );
        preferences.finish(e);
    }
    root.finish(e);
    errors.truncate(MAX_ERRORS);
    errors
}

fn validate_window(window: &Value, at: &str, e: &mut Vec<FieldError>) {
    let Some(mut window) = Fields::of(Some(window), at, e) else {
        return;
    };
    string(window.take("id"), &format!("{at}/id"), MAX_ID, e);
    string(window.take("app"), &format!("{at}/app"), MAX_ID, e);
    let route = format!("{at}/route");
    if let Some(text) = string(window.take("route"), &route, MAX_ROUTE, e)
        && !text.starts_with('/')
    {
        e.push(FieldError::new(route, "must start with /"));
    }
    for (key, min) in [("x", -MAX_PX), ("y", -MAX_PX), ("w", 0), ("h", 0)] {
        let value = window.take(key).and_then(Value::as_i64);
        if !value.is_some_and(|v| (min..=MAX_PX).contains(&v)) {
            e.push(FieldError::new(
                format!("{at}/{key}"),
                format!("must be an integer from {min} to {MAX_PX}"),
            ));
        }
    }
    choice(window.take("state"), &format!("{at}/state"), &STATES, e);
    let snap = format!("{at}/snap");
    if let Some(value) = nullable(window.take("snap"), &snap, e) {
        choice(Some(value), &snap, &SNAPS, e);
    }
    window.finish(e);
}

/// An object's members, taken one by one; [`Fields::finish`] reports the
/// others as unknown.
struct Fields<'a> {
    members: &'a Map<String, Value>,
    at: &'a str,
    taken: Vec<&'static str>,
}

impl<'a> Fields<'a> {
    /// The members of `value`, or `None` (reported) when it is no object.
    fn of(value: Option<&'a Value>, at: &'a str, e: &mut Vec<FieldError>) -> Option<Self> {
        let Some(members) = value.and_then(Value::as_object) else {
            e.push(FieldError::new(at, "must be an object"));
            return None;
        };
        Some(Self {
            members,
            at,
            taken: Vec::new(),
        })
    }

    fn take(&mut self, key: &'static str) -> Option<&'a Value> {
        self.taken.push(key);
        self.members.get(key)
    }

    fn finish(self, e: &mut Vec<FieldError>) {
        for key in self.members.keys() {
            if !self.taken.contains(&key.as_str()) {
                e.push(FieldError::new(
                    format!("{}/{}", self.at, escape(key)),
                    "is not a known field",
                ));
            }
        }
    }
}

/// `key` as a JSON pointer token (RFC 6901).
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// `value` unless it is `null`; a missing member is reported.
fn nullable<'a>(value: Option<&'a Value>, at: &str, e: &mut Vec<FieldError>) -> Option<&'a Value> {
    if value.is_none() {
        e.push(FieldError::new(at, "is required"));
    }
    value.filter(|v| !v.is_null())
}

/// Checks `value` is an array of at most `max` items, each with `item`.
fn array(
    value: Option<&Value>,
    at: &str,
    max: usize,
    e: &mut Vec<FieldError>,
    item: fn(&Value, &str, &mut Vec<FieldError>),
) {
    match value.and_then(Value::as_array) {
        Some(items) if items.len() > max => {
            e.push(FieldError::new(at, format!("at most {max} items")));
        }
        Some(items) => {
            for (i, value) in items.iter().enumerate() {
                item(value, &format!("{at}/{i}"), e);
            }
        }
        None => e.push(FieldError::new(at, "must be an array")),
    }
}

/// A window id or app id.
fn id(value: &Value, at: &str, e: &mut Vec<FieldError>) {
    string(Some(value), at, MAX_ID, e);
}

/// `value` when it is a string of 1 to `max` characters.
fn string<'a>(
    value: Option<&'a Value>,
    at: &str,
    max: usize,
    e: &mut Vec<FieldError>,
) -> Option<&'a str> {
    let text = value
        .and_then(Value::as_str)
        // PostgreSQL's `jsonb` cannot store U+0000.
        .filter(|s| !s.is_empty() && s.chars().count() <= max && !s.contains('\0'));
    if text.is_none() {
        e.push(FieldError::new(
            at,
            format!("must be a string of 1 to {max} characters other than U+0000"),
        ));
    }
    text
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
        let mut nul = state(1);
        nul["windows"][0]["route"] = "/files/\u{0}".into();
        assert_eq!(pointers(&validate(&nul)), ["/windows/0/route"]);
        let mut unset = state(1);
        unset["windows"][0].as_object_mut().unwrap().remove("snap");
        unset.as_object_mut().unwrap().remove("focused");
        assert_eq!(pointers(&validate(&unset)), ["/windows/0/snap", "/focused"]);
        let mut many = state(0);
        for i in 0..200 {
            many[format!("k{i}")] = 0.into();
        }
        assert_eq!(validate(&many).len(), MAX_ERRORS);
        let mut missing = state(0);
        missing.as_object_mut().unwrap().remove("dock");
        assert_eq!(validate(&missing)[0].detail, "must be an object");
        assert_eq!(pointers(&validate(&missing)), ["/dock"]);
    }
}
