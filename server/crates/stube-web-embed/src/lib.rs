//! Embeds a module's web UI (its Vite build) into the server binary (client-architecture
//! design D5).
//!
//! A module adds `c.add(stube_web_embed::bundle!("web/dist"))` in `contribute` and calls
//! [`track`] from its `build.rs`.
//!
//! `bundle!` reads `stube-bundle.json` (written by `@stube/vite-plugin`) at compile time
//! and expands to a `const`-evaluable `stube_sdk::web::WebBundle` whose files are
//! `include_bytes!` of every file the metadata lists. When the directory has no metadata,
//! it expands to an unbuilt bundle (`meta.built == false`, no files, and
//! `<crate package name>/<directory>` as `module`, unique even for a crate with several
//! modules), so `cargo check` needs no Node. With `STUBE_WEB_REQUIRED=1`, as the release
//! pipeline sets, a missing build is a compile error instead.
//!
//! The macro's output names `::stube_sdk`, so the calling crate depends on `stube-sdk`.

/// Embeds the Vite build in a directory relative to the calling crate's `Cargo.toml`.
///
/// ```ignore
/// fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
///     c.add(stube_web_embed::bundle!("web/dist"));
///     Ok(())
/// }
/// ```
pub use stube_web_embed_macros::bundle;

/// Tells Cargo, from a `build.rs`, to recompile the crate when `dir` (relative to the
/// crate's `Cargo.toml`) or `STUBE_WEB_REQUIRED` changes, so `bundle!` sees a build that
/// appears after the first compile.
///
/// ```no_run
/// // In `fn main` of build.rs:
/// stube_web_embed::track("web/dist");
/// ```
///
/// While `dir` does not exist it tracks the nearest existing parent instead, because
/// Cargo reruns a build script on every build for a path that is missing. Cargo scans a
/// tracked directory recursively, so until the first `make web` an edit anywhere under
/// that parent (`web/`, including `node_modules`) recompiles the module crate.
#[expect(
    clippy::print_stdout,
    reason = "Cargo reads build-script instructions from standard output"
)]
pub fn track(dir: &str) {
    let tracked = std::path::Path::new(dir)
        .ancestors()
        .find(|path| path.as_os_str().is_empty() || path.exists())
        .filter(|path| !path.as_os_str().is_empty())
        .map_or(".", |path| path.to_str().unwrap_or(dir));
    println!("cargo::rerun-if-changed={tracked}");
    println!("cargo::rerun-if-env-changed=STUBE_WEB_REQUIRED");
}
