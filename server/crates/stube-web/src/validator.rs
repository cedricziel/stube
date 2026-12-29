//! The `WebBundle` validator (design D5): refuses at startup the bundles the shell could
//! not load, and lists what only deserves a warning.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use stube_sdk::contributions::{AllContributions, ContributionError, ContributionValidator};
use stube_sdk::web::{Runtime, WebBundle};
use stube_sdk::web_contract::WEB_CONTRACT_VERSION;
use stube_sdk::{Contribution as _, DuplicateValidator, Validators};

use crate::serve::content_type;

/// The largest bundle the server embeds and serves. It bounds the size of the image and what
/// the server keeps mapped; what a page loads first has its own budget in the Vite plugin.
pub const MAX_BUNDLE_BYTES: usize = 16 * 1024 * 1024;

/// The only background slot the shell has.
const MINI_PLAYER: &str = "mini-player";

/// The Svelte version of the embedded shell's runtime (its `stube-shell.json`), or the
/// workspace's (`web/packages/sdk/shared-specifiers.json`) when the shell is not built.
pub const SHELL_SVELTE: &str = include!(concat!(env!("OUT_DIR"), "/shell_svelte.rs"));

/// Checks every `WebBundle` against the shell built with Svelte `svelte`.
#[derive(Debug, Clone)]
pub struct WebBundleValidator {
    svelte: String,
}

impl WebBundleValidator {
    /// A validator for bundles loaded by a shell built with Svelte `svelte`.
    #[must_use]
    pub fn new(svelte: impl Into<String>) -> Self {
        Self {
            svelte: svelte.into(),
        }
    }

    /// Registers the validator for the shell compiled into this binary.
    ///
    /// # Errors
    ///
    /// Another validator already handles `web-bundle`.
    pub fn register(validators: &mut Validators) -> Result<(), DuplicateValidator> {
        validators.register::<WebBundle>(Box::new(Self::new(SHELL_SVELTE)))
    }
}

impl ContributionValidator for WebBundleValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        let mut per_module: BTreeMap<&str, usize> = BTreeMap::new();
        for (module, bundle) in all.get::<WebBundle>() {
            *per_module.entry(module).or_default() += 1;
            if per_module[module] == 2 {
                errors.push(error(
                    module,
                    bundle,
                    "a module contributes at most one web bundle",
                ));
            }
            if bundle.meta.built && bundle.module != module {
                errors.push(ContributionError {
                    modules: vec![module, bundle.module],
                    kind: WebBundle::KIND,
                    item: bundle.module.to_owned(),
                    reason: format!(
                        "module `{module}` contributes the web bundle of module `{}`",
                        bundle.module
                    ),
                });
            }
            for reason in self.problems(bundle) {
                errors.push(error(module, bundle, &reason));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

impl WebBundleValidator {
    /// Everything else that makes `bundle` unusable.
    fn problems(&self, bundle: &WebBundle) -> Vec<String> {
        // An unbuilt bundle has no metadata to check; it only warns.
        if !bundle.meta.built {
            return Vec::new();
        }
        let meta = &bundle.meta;
        let mut problems = Vec::new();
        if !contract_matches(meta.contract) {
            problems.push(format!(
                "contract range `{}` does not match web contract {WEB_CONTRACT_VERSION}",
                meta.contract
            ));
        }
        if let Runtime::Shared { svelte } = meta.runtime
            && svelte != self.svelte
        {
            problems.push(format!(
                "the bundle was compiled with Svelte {svelte} but the shell uses Svelte {}; \
                 rebuild it against the workspace catalog or switch it to the `bundled` runtime",
                self.svelte
            ));
        }
        let mut size = 0_usize;
        let mut paths = BTreeSet::new();
        for file in bundle.files {
            size = size.saturating_add(file.bytes.len());
            if let Some(reason) = path_problem(file.path) {
                problems.push(format!("file `{}`: {reason}", file.path));
            }
            if !paths.insert(file.path) {
                problems.push(format!("file `{}` is listed twice", file.path));
            }
        }
        if size > MAX_BUNDLE_BYTES {
            problems.push(format!(
                "the bundle's files total {size} bytes, more than the {MAX_BUNDLE_BYTES} allowed"
            ));
        }
        if bundle.file(meta.entry).is_none() {
            problems.push(format!(
                "entry `{}` is not among the bundle's files",
                meta.entry
            ));
        } else if content_type(meta.entry) != Some("text/javascript") {
            problems.push(format!("entry `{}` is not a `.js` file", meta.entry));
        }
        for css in meta.css {
            if bundle.file(css).is_none() {
                problems.push(format!(
                    "stylesheet `{css}` is not among the bundle's files"
                ));
            } else if content_type(css) != Some("text/css") {
                problems.push(format!("stylesheet `{css}` is not a `.css` file"));
            }
        }
        let mut ids = BTreeSet::new();
        for background in meta.backgrounds {
            if !ids.insert(background.id) {
                problems.push(format!(
                    "background surface `{}` is declared twice",
                    background.id
                ));
            }
            if background.slot != MINI_PLAYER {
                problems.push(format!(
                    "background surface `{}` uses slot `{}`; the only slot is `{MINI_PLAYER}`",
                    background.id, background.slot
                ));
            }
        }
        problems
    }
}

fn error(module: &'static str, bundle: &WebBundle, reason: &str) -> ContributionError {
    ContributionError {
        modules: vec![module],
        kind: WebBundle::KIND,
        item: bundle.module.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Whether the semver range `range` admits [`WEB_CONTRACT_VERSION`].
fn contract_matches(range: &str) -> bool {
    let Ok(version) = stube_sdk::semver::Version::parse(WEB_CONTRACT_VERSION) else {
        return false;
    };
    stube_sdk::semver::VersionReq::parse(range).is_ok_and(|req| req.matches(&version))
}

/// Why `path` cannot be a bundle file: it must be relative, use `/` between non-empty
/// segments without `.` or `..`, and have an extension on design D2's allow-list.
fn path_problem(path: &str) -> Option<&'static str> {
    if path.is_empty() || path.starts_with('/') {
        return Some("the path must be relative");
    }
    // A URL path reaches only these characters unchanged: no `?`, `#`, `%`, spaces,
    // backslashes or control characters.
    if !path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_' | '~' | '@' | '+'))
    {
        return Some("the path may hold only ASCII letters, digits and `/ . - _ ~ @ +`");
    }
    if path
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Some("the path contains an empty, `.` or `..` segment");
    }
    if content_type(path).is_none() {
        return Some("the extension is not one the server serves");
    }
    None
}

/// Something about the bundles worth logging at startup that does not stop it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BundleWarning {
    /// The module was compiled without its built UI; the manifest lists it as `not-built`.
    NotBuilt {
        /// The contributing module.
        module: &'static str,
    },
    /// More than one module starts a mini-player surface on its own; the last one to
    /// start replaces the others.
    SeveralAutostartMiniPlayers {
        /// Each `(module, surface)` that autostarts in the mini-player slot.
        surfaces: Vec<(&'static str, &'static str)>,
    },
}

impl fmt::Display for BundleWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotBuilt { module } => write!(
                f,
                "module `{module}` was compiled without its web UI; build it with `make web`"
            ),
            Self::SeveralAutostartMiniPlayers { surfaces } => {
                let list: Vec<String> = surfaces
                    .iter()
                    .map(|(module, id)| format!("`{module}/{id}`"))
                    .collect();
                write!(
                    f,
                    "several surfaces autostart in the mini-player, only one is shown: {}",
                    list.join(", ")
                )
            }
        }
    }
}

/// The warnings about the validated bundles in `all`.
#[must_use]
pub fn bundle_warnings(all: &AllContributions) -> Vec<BundleWarning> {
    let mut warnings = Vec::new();
    let mut autostart = Vec::new();
    for (module, bundle) in all.get::<WebBundle>() {
        if !bundle.meta.built {
            warnings.push(BundleWarning::NotBuilt { module });
        }
        autostart.extend(
            bundle
                .meta
                .backgrounds
                .iter()
                .filter(|b| b.autostart && b.slot == MINI_PLAYER)
                .map(|b| (module, b.id)),
        );
    }
    if autostart.len() > 1 {
        warnings.push(BundleWarning::SeveralAutostartMiniPlayers {
            surfaces: autostart,
        });
    }
    warnings
}

#[cfg(test)]
mod tests {
    use stube_sdk::contributions::{self, Contributions};
    use stube_sdk::web::{BackgroundDecl, WebBundleMeta, WebFile};
    use stube_sdk::{Manifest, Module, ModuleError, Registry};

    use super::*;

    const FILES: &[WebFile] = &[
        WebFile::new("index-AbC12345.js", b"export function mount() {}"),
        WebFile::new("index-AbC12345.css", b":host{}"),
    ];

    fn meta() -> WebBundleMeta {
        WebBundleMeta::new(
            "^1",
            Runtime::Shared { svelte: "5.60.2" },
            "index-AbC12345.js",
        )
        .css(&["index-AbC12345.css"])
    }

    fn bundle(module: &'static str, meta: WebBundleMeta, files: &'static [WebFile]) -> WebBundle {
        WebBundle::new(module, meta, files)
    }

    struct Contributes {
        id: &'static str,
        bundles: Vec<WebBundle>,
    }

    impl Module for Contributes {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.id, "1.0.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            for bundle in &self.bundles {
                c.add(*bundle);
            }
            Ok(())
        }
    }

    fn collect(
        modules: Vec<(&'static str, Vec<WebBundle>)>,
    ) -> Result<AllContributions, Vec<ContributionError>> {
        let mut registry = Registry::default();
        for (id, bundles) in modules {
            registry
                .register(Box::new(Contributes { id, bundles }))
                .unwrap();
        }
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let mut validators = Validators::new();
        validators
            .register::<WebBundle>(Box::new(WebBundleValidator::new("5.60.2")))
            .unwrap();
        contributions::collect(&order, &validators).map(|c| c.contributions)
    }

    fn refused(modules: Vec<(&'static str, Vec<WebBundle>)>) -> Vec<String> {
        collect(modules)
            .err()
            .unwrap_or_else(|| panic!("the bundles were accepted"))
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn one(module: &'static str, bundle: WebBundle) -> Vec<String> {
        refused(vec![(module, vec![bundle])])
    }

    #[test]
    fn accepts_valid_bundle() {
        let all = collect(vec![("notes", vec![bundle("notes", meta(), FILES)])]).unwrap();
        assert_eq!(bundle_warnings(&all), []);
    }

    #[test]
    fn refuses_contract_mismatch() {
        let mut meta = meta();
        meta.contract = "^2";
        let errors = one("notes", bundle("notes", meta, FILES));
        assert!(
            errors[0].contains("`notes`") && errors[0].contains("^2"),
            "{errors:?}"
        );
        let mut meta = self::meta();
        meta.contract = "not a range";
        assert_eq!(one("notes", bundle("notes", meta, FILES)).len(), 1);
    }

    #[test]
    fn refuses_svelte_mismatch_naming_both_versions() {
        let mut meta = meta();
        meta.runtime = Runtime::Shared { svelte: "5.59.0" };
        let errors = one("notes", bundle("notes", meta, FILES));
        assert_eq!(errors.len(), 1, "{errors:?}");
        for part in ["5.59.0", "5.60.2", "`bundled`", "rebuild"] {
            assert!(errors[0].contains(part), "{part}: {errors:?}");
        }
        // A bundled runtime carries its own Svelte.
        let mut meta = self::meta();
        meta.runtime = Runtime::Bundled;
        assert!(collect(vec![("notes", vec![bundle("notes", meta, FILES)])]).is_ok());
    }

    #[test]
    fn refuses_path_escape() {
        for (path, part) in [
            ("../secrets.js", "`..`"),
            ("a/../../b.js", "`..`"),
            ("/etc/passwd.js", "relative"),
            ("a//b.js", "empty"),
            ("./a.js", "`.`"),
            ("a\\..\\b.js", "ASCII letters"),
            ("view?x.js", "ASCII letters"),
            ("a#b.js", "ASCII letters"),
            ("a%41.js", "ASCII letters"),
            ("a b.js", "ASCII letters"),
            ("notes.txt", "extension"),
            ("index.html", "extension"),
        ] {
            let files: &'static [WebFile] = Box::leak(Box::new([
                FILES[0],
                FILES[1],
                WebFile::new(Box::leak(path.to_owned().into_boxed_str()), b""),
            ]));
            let errors = one("notes", bundle("notes", meta(), files));
            assert_eq!(errors.len(), 1, "{path}: {errors:?}");
            assert!(
                errors[0].contains("`notes`")
                    && errors[0].contains(path)
                    && errors[0].contains(part),
                "{path}: {errors:?}"
            );
        }
    }

    #[test]
    fn refuses_missing_entry() {
        let mut meta = meta();
        meta.entry = "main-AbC12345.js";
        let errors = one("notes", bundle("notes", meta, FILES));
        assert!(
            errors[0].contains("`notes`") && errors[0].contains("main-AbC12345.js"),
            "{errors:?}"
        );
        let meta = self::meta().css(&["missing.css"]);
        let errors = one("notes", bundle("notes", meta, FILES));
        assert!(errors[0].contains("missing.css"), "{errors:?}");
        // The entry must be a script and the stylesheets CSS.
        let mut meta = self::meta();
        meta.entry = "index-AbC12345.css";
        let errors = one("notes", bundle("notes", meta, FILES));
        assert!(errors[0].contains("not a `.js` file"), "{errors:?}");
        let meta = self::meta().css(&["index-AbC12345.js"]);
        let errors = one("notes", bundle("notes", meta, FILES));
        assert!(errors[0].contains("not a `.css` file"), "{errors:?}");
    }

    #[test]
    fn refuses_duplicate_file() {
        const TWICE: &[WebFile] = &[FILES[0], FILES[1], FILES[0]];
        let errors = one("notes", bundle("notes", meta(), TWICE));
        assert!(errors[0].contains("listed twice"), "{errors:?}");
    }

    #[test]
    fn refuses_foreign_module_id() {
        let errors = one("photos", bundle("files", meta(), FILES));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].contains("`photos`") && errors[0].contains("`files`"),
            "{errors:?}"
        );
        // Its other problems name only the contributing module.
        let mut meta = meta();
        meta.contract = "^2";
        let errors = one("photos", bundle("files", meta, FILES));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[1].starts_with("module `photos`:"), "{errors:?}");
    }

    #[test]
    fn refuses_second_bundle_of_a_module() {
        let errors = refused(vec![(
            "notes",
            vec![
                bundle("notes", meta(), FILES),
                WebBundle::new("notes/web/dist", WebBundleMeta::unbuilt(), &[]),
            ],
        )]);
        assert!(
            errors.iter().any(|e| e.contains("at most one")),
            "{errors:?}"
        );
    }

    #[test]
    fn refuses_oversized_bundle() {
        static BIG: [u8; MAX_BUNDLE_BYTES] = [0; MAX_BUNDLE_BYTES];
        static FILES_BIG: &[WebFile] = &[
            WebFile::new("index-AbC12345.js", b"export {}"),
            WebFile::new("index-AbC12345.css", b""),
            WebFile::new("data.wasm", &BIG),
        ];
        let errors = one("notes", bundle("notes", meta(), FILES_BIG));
        assert!(errors[0].contains("16777225 bytes"), "{errors:?}");
    }

    #[test]
    fn refuses_unknown_background_slot() {
        const SIDEBAR: &[BackgroundDecl] = &[BackgroundDecl::new("radio", "sidebar", "Radio")];
        const TWICE: &[BackgroundDecl] = &[
            BackgroundDecl::new("player", MINI_PLAYER, "Player"),
            BackgroundDecl::new("player", MINI_PLAYER, "Player"),
        ];
        let meta = meta().backgrounds(SIDEBAR);
        let errors = one("music", bundle("music", meta, FILES));
        assert!(
            errors[0].contains("`radio`") && errors[0].contains("`sidebar`"),
            "{errors:?}"
        );
        let meta = self::meta().backgrounds(TWICE);
        let errors = one("music", bundle("music", meta, FILES));
        assert!(errors[0].contains("twice"), "{errors:?}");
    }

    #[test]
    fn unbuilt_bundle_only_warns() {
        let unbuilt = WebBundle::new("stube-notes/web/dist", WebBundleMeta::unbuilt(), &[]);
        let all = collect(vec![("notes", vec![unbuilt])]).unwrap();
        let warnings = bundle_warnings(&all);
        assert_eq!(warnings, [BundleWarning::NotBuilt { module: "notes" }]);
        assert!(warnings[0].to_string().contains("make web"));
    }

    #[test]
    fn second_autostart_mini_player_only_warns() {
        let player = |id| [BackgroundDecl::new(id, MINI_PLAYER, "Player").autostart(true)];
        let music: &'static [BackgroundDecl] = Box::leak(Box::new(player("player")));
        let radio: &'static [BackgroundDecl] = Box::leak(Box::new(player("tuner")));
        let all = collect(vec![
            (
                "music",
                vec![bundle("music", meta().backgrounds(music), FILES)],
            ),
            (
                "radio",
                vec![bundle("radio", meta().backgrounds(radio), FILES)],
            ),
        ])
        .unwrap();
        let warnings = bundle_warnings(&all);
        assert_eq!(
            warnings,
            [BundleWarning::SeveralAutostartMiniPlayers {
                surfaces: vec![("music", "player"), ("radio", "tuner")]
            }]
        );
        assert!(warnings[0].to_string().contains("`music/player`"));
    }

    #[test]
    fn shell_svelte_is_the_embedded_runtime_version() {
        let shell = crate::Shell::embedded().unwrap();
        let text = if shell.built() {
            String::from_utf8(shell.file("stube-shell.json").unwrap().to_vec()).unwrap()
        } else {
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../web/packages/sdk/shared-specifiers.json"
            );
            std::fs::read_to_string(path).unwrap()
        };
        let list: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(list["svelte"], SHELL_SVELTE);
    }
}
