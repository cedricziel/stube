//! Web bundles (client-architecture design D5): a module's web UI, embedded at compile
//! time by `stube_web_embed::bundle!` and served by the core under `/ui/modules/{id}/`.
//!
//! The types are plain data with `const` constructors, so the embedding macro can build a
//! bundle in a `const` and a WASM module can return the same data as JSON.

use std::fmt;

use crate::contributions::Contribution;

/// A module's web UI: its metadata and every file of its build.
///
/// The `stube-web` crate validates it at startup (contract range, runtime, paths, size).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct WebBundle {
    /// The module the bundle belongs to; also its key, so a module has at most one. For a
    /// bundle that was not built it is `<crate package name>/<build directory>`, because the
    /// metadata that names the module is missing.
    pub module: &'static str,
    /// The metadata from `stube-bundle.json`.
    pub meta: WebBundleMeta,
    /// Every file of the build, relative to the build directory.
    pub files: &'static [WebFile],
}

impl WebBundle {
    /// A bundle of `module`.
    #[must_use]
    pub const fn new(module: &'static str, meta: WebBundleMeta, files: &'static [WebFile]) -> Self {
        Self {
            module,
            meta,
            files,
        }
    }

    /// The file at `path`, if the bundle has one.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&'static WebFile> {
        self.files.iter().find(|file| file.path == path)
    }
}

impl Contribution for WebBundle {
    const KIND: &'static str = "web-bundle";

    fn key(&self) -> Option<String> {
        Some(self.module.to_owned())
    }
}

/// One file of a web bundle.
#[derive(Clone, Copy)]
pub struct WebFile {
    /// The path relative to the build directory, such as `index-3f9a.js`.
    pub path: &'static str,
    /// The file's content.
    pub bytes: &'static [u8],
}

impl WebFile {
    /// A file at `path` with `bytes`.
    #[must_use]
    pub const fn new(path: &'static str, bytes: &'static [u8]) -> Self {
        Self { path, bytes }
    }
}

impl fmt::Debug for WebFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebFile")
            .field("path", &self.path)
            .field("len", &self.bytes.len())
            .finish()
    }
}

/// The metadata of a web bundle, written by `@stube/vite-plugin` to `stube-bundle.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct WebBundleMeta {
    /// The web contract range the bundle needs, such as `^1`.
    pub contract: &'static str,
    /// How the bundle gets its framework runtime.
    pub runtime: Runtime,
    /// The entry module's path.
    pub entry: &'static str,
    /// The stylesheets the shell adds to every window of the module.
    pub css: &'static [&'static str],
    /// How the module's windows open.
    pub windows: WindowDefaults,
    /// Background surfaces, such as a mini-player.
    pub backgrounds: &'static [BackgroundDecl],
    /// Object types any window may accept (documentation for "Send to").
    pub accepts: &'static [&'static str],
    /// `false` when the build directory was missing at compile time; the bundle then has
    /// no files and the shell lists the module without a UI.
    pub built: bool,
}

impl WebBundleMeta {
    /// The metadata of a built bundle with `entry`, no stylesheets, several windows (as
    /// `@stube/vite-plugin` defaults), no background surfaces and no accepted types.
    #[must_use]
    pub const fn new(contract: &'static str, runtime: Runtime, entry: &'static str) -> Self {
        Self {
            contract,
            runtime,
            entry,
            css: &[],
            windows: WindowDefaults::new(true),
            backgrounds: &[],
            accepts: &[],
            built: true,
        }
    }

    /// The metadata of a bundle whose build directory was missing at compile time.
    #[must_use]
    pub const fn unbuilt() -> Self {
        let mut meta = Self::new("", Runtime::Bundled, "");
        meta.built = false;
        meta
    }

    /// Sets the stylesheets.
    #[must_use]
    pub const fn css(mut self, css: &'static [&'static str]) -> Self {
        self.css = css;
        self
    }

    /// Sets the window defaults.
    #[must_use]
    pub const fn windows(mut self, windows: WindowDefaults) -> Self {
        self.windows = windows;
        self
    }

    /// Sets the background surfaces.
    #[must_use]
    pub const fn backgrounds(mut self, backgrounds: &'static [BackgroundDecl]) -> Self {
        self.backgrounds = backgrounds;
        self
    }

    /// Sets the accepted object types.
    #[must_use]
    pub const fn accepts(mut self, accepts: &'static [&'static str]) -> Self {
        self.accepts = accepts;
        self
    }
}

/// How a bundle gets its framework runtime (design D4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Runtime {
    /// Imports Svelte, `@stube/sdk` and `@stube/ui` from the shell's import map; compiled
    /// against exactly this Svelte version.
    Shared {
        /// The Svelte version the bundle was compiled with.
        svelte: &'static str,
    },
    /// Carries its own framework runtime and imports only `@stube/sdk` from the import map.
    Bundled,
}

/// How a module's windows open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct WindowDefaults {
    /// Whether the module may have more than one window.
    pub multi: bool,
    /// The initial size in CSS pixels (width, height).
    pub default_size: Option<(u32, u32)>,
    /// The smallest size in CSS pixels (width, height).
    pub min_size: Option<(u32, u32)>,
}

impl WindowDefaults {
    /// Defaults without sizes.
    #[must_use]
    pub const fn new(multi: bool) -> Self {
        Self {
            multi,
            default_size: None,
            min_size: None,
        }
    }

    /// Sets the initial size.
    #[must_use]
    pub const fn default_size(mut self, width: u32, height: u32) -> Self {
        self.default_size = Some((width, height));
        self
    }

    /// Sets the smallest size.
    #[must_use]
    pub const fn min_size(mut self, width: u32, height: u32) -> Self {
        self.min_size = Some((width, height));
        self
    }
}

/// A background surface a bundle exports (design D12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct BackgroundDecl {
    /// The surface id, unique within the bundle.
    pub id: &'static str,
    /// The shell slot it renders in; only `mini-player` exists.
    pub slot: &'static str,
    /// The surface's title.
    pub title: &'static str,
    /// Whether the shell starts it when the desktop loads (a restored music queue).
    pub autostart: bool,
}

impl BackgroundDecl {
    /// A surface that does not start on its own.
    #[must_use]
    pub const fn new(id: &'static str, slot: &'static str, title: &'static str) -> Self {
        Self {
            id,
            slot,
            title,
            autostart: false,
        }
    }

    /// Sets whether the shell starts the surface when the desktop loads.
    #[must_use]
    pub const fn autostart(mut self, autostart: bool) -> Self {
        self.autostart = autostart;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Contribution;

    #[test]
    fn bundle_key_is_module_id() {
        const FILES: &[WebFile] = &[WebFile::new("index-abc.js", b"export {}")];
        let bundle = WebBundle::new(
            "notes",
            WebBundleMeta::new("^1", Runtime::Bundled, "index-abc.js"),
            FILES,
        );
        assert_eq!(WebBundle::KIND, "web-bundle");
        assert_eq!(bundle.key().as_deref(), Some("notes"));
        assert!(bundle.meta.built);
    }
}
