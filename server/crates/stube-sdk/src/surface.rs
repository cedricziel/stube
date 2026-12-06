//! Client surfaces (design D14, R57): how apps compiled without a module
//! still integrate it — navigation, deep links, "open with" and share
//! targets. The module list publishes them unchanged for enabled modules.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};

/// A module's client surface; one per module.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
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
}

/// A navigation entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NavEntry {
    /// The label.
    pub name: &'static str,
    /// An icon name from the shared `stube_ui` icon set.
    pub icon: &'static str,
}

/// A route that handles a MIME type; `type/*` matches every subtype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
    pub fn nav(mut self, name: &'static str, icon: &'static str) -> Self {
        self.nav = Some(NavEntry { name, icon });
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

    /// Every problem with the surface.
    fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if let Some(nav) = &self.nav {
            if nav.name.trim().is_empty() {
                problems.push("the navigation entry has no name".into());
            }
            let icon_ok = !nav.icon.is_empty()
                && nav.icon.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                });
            if !icon_ok {
                problems.push(format!("icon `{}` is not an icon name", nav.icon));
            }
        }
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
        for (module, surface) in all.get::<ClientSurface>() {
            *per_module.entry(module).or_default() += 1;
            for route in &surface.routes {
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
        into_result(errors)
    }
}
