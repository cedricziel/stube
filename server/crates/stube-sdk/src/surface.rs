//! Client surfaces (design D14, R57): how apps compiled without a module
//! still integrate it — navigation, deep links, "open with" and share
//! targets. The module list publishes them unchanged for enabled modules.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use utoipa::ToSchema;

use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};

/// A module's client surface; one per module.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
#[non_exhaustive]
pub struct ClientSurface {
    /// The navigation entry, if the module has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nav: Option<NavEntry>,
    /// Deep-link route patterns, such as `/calendar/event/{id}`.
    pub routes: Vec<&'static str>,
    /// Routes that open content of a MIME type.
    pub open_with: Vec<MimeRoute>,
    /// Routes that accept shared content of a MIME type.
    pub share_targets: Vec<MimeRoute>,
    /// Further apps of the module, each with an icon of its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<AppEntry>,
    /// Whether this module offers session-specific launcher entries through its
    /// authenticated apps endpoint. The manifest contains no private entries.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dynamic_apps: bool,
}

/// An app a module offers beside its own navigation entry (notes-app design D1). Clients
/// show it like a module of its own, with the module's web bundle; it is on exactly when
/// the module is, and reading the module is what it takes to open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[non_exhaustive]
pub struct AppEntry {
    /// The app's id, unique among modules and apps; the bundle finds it in `ctx.module.id`.
    pub id: &'static str,
    /// Its navigation entry.
    pub nav: NavEntry,
    /// Its deep-link route patterns, `/<id>` or below it.
    pub routes: Vec<&'static str>,
}

impl AppEntry {
    /// The app `id`, shown as `name` with `icon` from the shared icon set.
    #[must_use]
    pub const fn new(id: &'static str, name: &'static str, icon: &'static str) -> Self {
        Self {
            id,
            nav: NavEntry::new(name, icon),
            routes: Vec::new(),
        }
    }

    /// Gives the app a name in another language, as [`NavEntry::named`] does.
    #[must_use]
    pub fn named(mut self, language: &'static str, name: &'static str) -> Self {
        self.nav = self.nav.named(language, name);
        self
    }

    /// Adds a deep-link route pattern.
    #[must_use]
    pub fn route(mut self, pattern: &'static str) -> Self {
        self.routes.push(pattern);
        self
    }

    /// Every problem with the app by itself.
    fn problems(&self) -> Vec<String> {
        let mut problems: Vec<String> = self.nav.problems().collect();
        if let Err(error) = crate::registry::check_id(self.id) {
            problems.push(error.to_string());
        }
        for route in &self.routes {
            if let Err(reason) = check_route(route) {
                problems.push(format!("route `{route}` {reason}"));
            }
            if !route
                .strip_prefix('/')
                .and_then(|rest| rest.strip_prefix(self.id))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            {
                problems.push(format!("route `{route}` is not below `/{}`", self.id));
            }
        }
        problems
            .into_iter()
            .map(|problem| format!("app `{}`: {problem}", self.id))
            .collect()
    }
}

/// A navigation entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[non_exhaustive]
pub struct NavEntry {
    /// The label, in English and in every language without a name of its own.
    pub name: &'static str,
    /// An icon name from the shared icon set, [`crate::icons::NAMES`]; the
    /// `ClientSurface` validator refuses any other name at startup.
    pub icon: &'static str,
    /// The label in other languages, by BCP 47 tag such as `de`. A client that uses one of
    /// them shows its name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<&'static str, &'static str>,
}

impl NavEntry {
    /// The entry `name` with `icon` from the shared icon set.
    #[must_use]
    pub const fn new(name: &'static str, icon: &'static str) -> Self {
        Self {
            name,
            icon,
            names: BTreeMap::new(),
        }
    }

    /// Gives the entry a name in `language`, a BCP 47 tag such as `de`.
    #[must_use]
    pub fn named(mut self, language: &'static str, name: &'static str) -> Self {
        self.names.insert(language, name);
        self
    }

    /// Every problem with the entry.
    fn problems(&self) -> impl Iterator<Item = String> {
        let name = self
            .name
            .trim()
            .is_empty()
            .then(|| "the navigation entry has no name".to_owned());
        let icon = (!crate::icons::contains(self.icon))
            .then(|| format!("icon `{}` is not in the shared icon set", self.icon));
        let names = self.names.iter().filter_map(|(language, name)| {
            if !is_language(language) {
                Some(format!("`{language}` is not a language tag"))
            } else if name.trim().is_empty() {
                Some(format!("the navigation entry has no name in `{language}`"))
            } else {
                None
            }
        });
        name.into_iter().chain(icon).chain(names)
    }
}

/// A route that handles a MIME type; `type/*` matches every subtype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct MimeRoute {
    /// The MIME type.
    pub mime: &'static str,
    /// The route pattern.
    pub route: &'static str,
}

impl ClientSurface {
    /// An empty surface.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the navigation entry.
    #[must_use]
    pub fn nav(self, name: &'static str, icon: &'static str) -> Self {
        self.nav_entry(NavEntry::new(name, icon))
    }

    /// Sets the navigation entry, for one with names in other languages.
    #[must_use]
    pub fn nav_entry(mut self, entry: NavEntry) -> Self {
        self.nav = Some(entry);
        self
    }

    /// Adds a deep-link route pattern.
    #[must_use]
    pub fn route(mut self, pattern: &'static str) -> Self {
        self.routes.push(pattern);
        self
    }

    /// Adds an "open with" handler.
    #[must_use]
    pub fn open_with(mut self, mime: &'static str, route: &'static str) -> Self {
        self.open_with.push(MimeRoute { mime, route });
        self
    }

    /// Adds a share target.
    #[must_use]
    pub fn share_target(mut self, mime: &'static str, route: &'static str) -> Self {
        self.share_targets.push(MimeRoute { mime, route });
        self
    }

    /// Advertises authenticated discovery at `GET /api/<module>/v1/apps`.
    /// Clients must check the module's read scope before fetching entries
    /// and resolve each app again on launch in the current household.
    #[must_use]
    pub const fn dynamic_apps(mut self) -> Self {
        self.dynamic_apps = true;
        self
    }

    /// Adds a further app of the module.
    #[must_use]
    pub fn app(mut self, app: AppEntry) -> Self {
        self.apps.push(app);
        self
    }

    /// Every problem with the surface.
    fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        problems.extend(self.nav.iter().flat_map(NavEntry::problems));
        problems.extend(self.apps.iter().flat_map(AppEntry::problems));
        let handlers = self.open_with.iter().chain(&self.share_targets);
        for route in self
            .routes
            .iter()
            .copied()
            .chain(handlers.clone().map(|h| h.route))
        {
            if let Err(reason) = check_route(route) {
                problems.push(format!("route `{route}` {reason}"));
            }
        }
        for handler in handlers {
            if !is_mime(handler.mime) {
                problems.push(format!("`{}` is not a MIME type", handler.mime));
            }
        }
        problems
    }
}

impl Contribution for ClientSurface {
    const KIND: &'static str = "client-surface";
}

/// A route pattern: `/`-separated segments, each a literal of unreserved
/// URL characters or a `{name}` parameter, with no parameter twice.
fn check_route(pattern: &str) -> Result<(), &'static str> {
    let Some(rest) = pattern.strip_prefix('/') else {
        return Err("must start with `/`");
    };
    let mut parameters = BTreeSet::new();
    for segment in rest.split('/') {
        if let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            let valid = name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if !valid {
                return Err("has a parameter that is not `{lowercase_name}`");
            }
            if !parameters.insert(name) {
                return Err("repeats a parameter");
            }
        } else if segment.is_empty()
            || !segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
        {
            return Err("has an empty segment or a character outside A-Z a-z 0-9 - . _ ~");
        }
    }
    Ok(())
}

/// A BCP 47 tag as clients compare it: a lowercase language, then further subtags.
fn is_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    parts.next().is_some_and(|language| {
        (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase())
    }) && parts.all(|part| {
        (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

/// A lowercase `type/subtype` with RFC 6838 restricted names; the subtype
/// may be `*`, and `*/*` matches everything. Lowercase because clients
/// compare MIME types as published.
fn is_mime(mime: &str) -> bool {
    let name = |s: &str| {
        s.len() <= 127
            && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && s.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(
                        b,
                        b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'.' | b'+'
                    )
            })
    };
    mime == "*/*"
        || mime
            .split_once('/')
            .is_some_and(|(kind, subtype)| name(kind) && (subtype == "*" || name(subtype)))
}

pub(crate) struct ClientSurfaceValidator;

impl ContributionValidator for ClientSurfaceValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        let mut per_module: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut route_owners: BTreeMap<&'static str, BTreeSet<&'static str>> = BTreeMap::new();
        let mut app_owners: BTreeMap<&'static str, Vec<&'static str>> = BTreeMap::new();
        for (module, surface) in all.get::<ClientSurface>() {
            *per_module.entry(module).or_default() += 1;
            for app in &surface.apps {
                app_owners.entry(app.id).or_default().push(module);
            }
            for route in surface
                .routes
                .iter()
                .chain(surface.apps.iter().flat_map(|app| &app.routes))
            {
                route_owners.entry(route).or_default().insert(module);
            }
            errors.extend(
                surface
                    .problems()
                    .into_iter()
                    .map(|reason| ContributionError {
                        modules: vec![module],
                        kind: ClientSurface::KIND,
                        item: module.to_owned(),
                        reason,
                    }),
            );
        }
        errors.extend(
            per_module
                .into_iter()
                .filter(|(_, count)| *count > 1)
                .map(|(module, _)| ContributionError {
                    modules: vec![module],
                    kind: ClientSurface::KIND,
                    item: module.to_owned(),
                    reason: "a module contributes at most one client surface".into(),
                }),
        );
        errors.extend(
            route_owners
                .into_iter()
                .filter(|(_, owners)| owners.len() > 1)
                .map(|(route, owners)| ContributionError {
                    modules: owners.into_iter().collect(),
                    kind: ClientSurface::KIND,
                    item: route.to_owned(),
                    reason: "several modules declare this deep-link route".into(),
                }),
        );
        let modules: BTreeSet<&'static str> = all.modules().collect();
        errors.extend(
            app_owners
                .into_iter()
                .filter(|(app, owners)| owners.len() > 1 || modules.contains(app))
                .map(|(app, owners)| ContributionError {
                    modules: owners,
                    kind: ClientSurface::KIND,
                    item: app.to_owned(),
                    reason: "a module or another app already has this id".into(),
                }),
        );
        into_result(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contributions::{Contributions, Validators, collect};
    use crate::{Manifest, Module, ModuleError, ModulesConfig, Registry};

    struct Shows(&'static str, ClientSurface);

    impl Module for Shows {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
            contributions.add(self.1.clone());
            Ok(())
        }
    }

    /// What startup says about modules with these surfaces; empty when it accepts them.
    fn refusal(modules: Vec<(&'static str, ClientSurface)>) -> String {
        let mut registry = Registry::default();
        for (id, surface) in modules {
            registry.register(Box::new(Shows(id, surface))).unwrap();
        }
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        collect(&order, &Validators::new())
            .err()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn with(app: AppEntry) -> ClientSurface {
        ClientSurface::new().nav("Files", "folder").app(app)
    }

    fn notes() -> AppEntry {
        AppEntry::new("notes", "Notes", "file-text")
            .route("/notes")
            .route("/notes/note/{id}")
    }

    #[test]
    fn an_app_of_its_own_is_accepted() {
        assert_eq!(refusal(vec![("files", with(notes()))]), "");
    }

    #[test]
    fn an_app_with_a_taken_id_is_refused() {
        let taken = "already has this id";
        let module = refusal(vec![
            ("files", with(notes())),
            ("notes", ClientSurface::new().nav("Notes", "file-text")),
        ]);
        assert!(module.contains(taken), "{module}");
        let app = refusal(vec![
            ("files", with(AppEntry::new("notes", "Notes", "file-text"))),
            ("photos", with(AppEntry::new("notes", "Notes", "file-text"))),
        ]);
        assert!(app.contains(taken), "{app}");
        let own = refusal(vec![(
            "files",
            with(AppEntry::new("files", "Files", "file-text")),
        )]);
        assert!(own.contains(taken), "{own}");
        let core = refusal(vec![(
            "files",
            with(AppEntry::new("search", "Search", "file-text")),
        )]);
        assert!(core.contains("reserved"), "{core}");
    }

    #[test]
    fn an_app_route_outside_its_id_is_refused() {
        for route in ["/files/notes", "/notes-old", "/notesx/{id}"] {
            let error = refusal(vec![("files", with(notes().route(route)))]);
            assert!(error.contains("is not below `/notes`"), "{route}: {error}");
        }
    }

    #[test]
    fn an_unknown_app_icon_is_refused() {
        let error = refusal(vec![(
            "files",
            with(AppEntry::new("notes", "Notes", "no-such-icon")),
        )]);
        assert!(error.contains("app `notes`"), "{error}");
        assert!(error.contains("not in the shared icon set"), "{error}");
    }

    #[test]
    fn a_surface_without_apps_is_published_as_before() {
        let json = |surface: ClientSurface| serde_json::to_value(surface).unwrap();
        assert_eq!(json(ClientSurface::new()).get("apps"), None);
        assert_eq!(json(ClientSurface::new()).get("dynamic_apps"), None);
        assert_eq!(
            json(with(notes()))["apps"],
            serde_json::json!([{
                "id": "notes",
                "nav": {"name": "Notes", "icon": "file-text"},
                "routes": ["/notes", "/notes/note/{id}"],
            }])
        );
    }

    #[test]
    fn a_name_in_another_language_needs_a_tag_and_words() {
        let error = |language, name| refusal(vec![("files", with(notes().named(language, name)))]);
        assert_eq!(error("de", "Notizen"), "");
        assert_eq!(error("de-AT", "Notizen"), "");
        assert!(error("de", " ").contains("no name in `de`"));
        for tag in ["", "German", "de_AT", "de-"] {
            assert!(
                error(tag, "Notizen").contains("not a language tag"),
                "{tag}"
            );
        }
        let own = ClientSurface::new().nav_entry(NavEntry::new("Files", "folder").named("de", ""));
        assert!(refusal(vec![("files", own)]).contains("no name in `de`"));
    }
}
