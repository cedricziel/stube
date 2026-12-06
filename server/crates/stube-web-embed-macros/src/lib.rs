//! The `bundle!` proc macro behind `stube-web-embed` (client-architecture design D5).
//!
//! Use it through `stube_web_embed::bundle!`; this crate exists only because a proc-macro
//! crate cannot also export `stube_web_embed::track`.

use std::path::{Component, Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use serde::Deserialize;
use syn::LitStr;

/// The metadata file `@stube/vite-plugin` writes next to the build output.
const METADATA: &str = "stube-bundle.json";

/// Set to `1` (the release pipeline does) to make a missing build a compile error.
const REQUIRED_VAR: &str = "STUBE_WEB_REQUIRED";

/// Embeds the Vite build in `dir` (relative to the calling crate's `Cargo.toml`) as a
/// `stube_sdk::web::WebBundle`. See `stube_web_embed::bundle!`.
#[proc_macro]
pub fn bundle(input: TokenStream) -> TokenStream {
    let dir = syn::parse_macro_input!(input as LitStr);
    expand(&dir).unwrap_or_else(|error| error.to_compile_error().into())
}

fn expand(dir: &LitStr) -> syn::Result<TokenStream> {
    let error = |message: String| syn::Error::new(dir.span(), message);
    let root = std::env::var_os("CARGO_MANIFEST_DIR")
        .ok_or_else(|| error("CARGO_MANIFEST_DIR is not set; build with Cargo".to_owned()))?;
    let dir_path = PathBuf::from(root).join(dir.value());
    let metadata_path = dir_path.join(METADATA);
    if !metadata_path.is_file() {
        if std::env::var_os(REQUIRED_VAR).is_some_and(|v| v == "1") {
            return Err(error(format!(
                "the web UI build `{}` has no {METADATA} and {REQUIRED_VAR}=1; build it with `make web`",
                dir.value()
            )));
        }
        return Ok(quote! {
            ::stube_sdk::web::WebBundle::new(
                ::core::concat!(::core::env!("CARGO_PKG_NAME"), "/", #dir),
                ::stube_sdk::web::WebBundleMeta::unbuilt(),
                &[],
            )
        }
        .into());
    }
    let source = std::fs::read_to_string(&metadata_path)
        .map_err(|e| error(format!("cannot read `{}`: {e}", metadata_path.display())))?;
    let metadata: Metadata = serde_json::from_str(&source)
        .map_err(|e| error(format!("invalid `{}`: {e}", metadata_path.display())))?;
    metadata.check(&dir_path).map_err(error)?;
    Ok(metadata.tokens(&dir_path, &metadata_path)?.into())
}

/// `stube-bundle.json`, as `web/packages/vite-plugin/src/metadata.ts` writes it.
#[derive(Deserialize)]
struct Metadata {
    id: String,
    contract: String,
    runtime: RuntimeJson,
    entry: String,
    css: Vec<String>,
    windows: WindowsJson,
    backgrounds: Vec<BackgroundJson>,
    accepts: Vec<String>,
    files: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
enum RuntimeJson {
    Shared { svelte: String },
    Bundled,
}

#[derive(Deserialize)]
struct WindowsJson {
    multi: bool,
    default_size: Option<[u32; 2]>,
    min_size: Option<[u32; 2]>,
}

#[derive(Deserialize)]
struct BackgroundJson {
    id: String,
    slot: String,
    title: String,
    #[serde(default)]
    autostart: bool,
}

impl Metadata {
    /// Refuses paths that leave the build directory (also through a symlink), files that
    /// are missing or listed twice, and an entry or stylesheet that is not one of the
    /// files. The server checks the rest.
    fn check(&self, dir: &Path) -> Result<(), String> {
        let canonical_dir = dir
            .canonicalize()
            .map_err(|e| format!("cannot resolve `{}`: {e}", dir.display()))?;
        let mut seen = std::collections::BTreeSet::new();
        for path in &self.files {
            if !seen.insert(path) {
                return Err(format!("bundle file `{path}` is listed twice"));
            }
            let inside = !path.is_empty()
                && !path.contains('\\')
                && Path::new(path)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)));
            if !inside {
                return Err(format!(
                    "bundle file `{path}` is not a relative path inside the build"
                ));
            }
            if !dir.join(path).is_file() {
                return Err(format!(
                    "bundle file `{path}` is missing from `{}`",
                    dir.display()
                ));
            }
            let resolved = dir
                .join(path)
                .canonicalize()
                .map_err(|e| format!("cannot resolve bundle file `{path}`: {e}"))?;
            if !resolved.starts_with(&canonical_dir) {
                return Err(format!("bundle file `{path}` resolves outside the build"));
            }
        }
        for path in std::iter::once(&self.entry).chain(&self.css) {
            if !self.files.contains(path) {
                return Err(format!("`{path}` is not listed in the bundle's files"));
            }
        }
        Ok(())
    }

    fn tokens(&self, dir: &Path, metadata_path: &Path) -> syn::Result<TokenStream2> {
        let str_path = |path: &Path| {
            path.to_str().map(str::to_owned).ok_or_else(|| {
                syn::Error::new(
                    Span::call_site(),
                    format!("`{}` is not valid UTF-8", path.display()),
                )
            })
        };
        let metadata_path = str_path(metadata_path)?;
        let mut files = Vec::with_capacity(self.files.len());
        for path in &self.files {
            let absolute = str_path(&dir.join(path))?;
            files.push(
                quote! { ::stube_sdk::web::WebFile::new(#path, ::core::include_bytes!(#absolute)) },
            );
        }
        let Self {
            id,
            contract,
            entry,
            css,
            accepts,
            ..
        } = self;
        let runtime = match &self.runtime {
            RuntimeJson::Shared { svelte } => {
                quote! { ::stube_sdk::web::Runtime::Shared { svelte: #svelte } }
            }
            RuntimeJson::Bundled => quote! { ::stube_sdk::web::Runtime::Bundled },
        };
        let multi = self.windows.multi;
        let mut windows = quote! { ::stube_sdk::web::WindowDefaults::new(#multi) };
        if let Some([w, h]) = self.windows.default_size {
            windows = quote! { #windows.default_size(#w, #h) };
        }
        if let Some([w, h]) = self.windows.min_size {
            windows = quote! { #windows.min_size(#w, #h) };
        }
        let backgrounds = self.backgrounds.iter().map(|b| {
            let BackgroundJson {
                id,
                slot,
                title,
                autostart,
            } = b;
            quote! {
                ::stube_sdk::web::BackgroundDecl::new(#id, #slot, #title).autostart(#autostart)
            }
        });
        // A `const` item, so the slices are `'static` even where the macro is used in a
        // function body.
        Ok(quote! {{
            // Rebuild when the metadata changes; `include_bytes!` tracks every file.
            const _: &[u8] = ::core::include_bytes!(#metadata_path);
            const BUNDLE: ::stube_sdk::web::WebBundle = ::stube_sdk::web::WebBundle::new(
                #id,
                ::stube_sdk::web::WebBundleMeta::new(#contract, #runtime, #entry)
                    .css(&[#(#css),*])
                    .windows(#windows)
                    .backgrounds(&[#(#backgrounds),*])
                    .accepts(&[#(#accepts),*]),
                &[#(#files),*],
            );
            BUNDLE
        }})
    }
}

#[cfg(test)]
mod tests {
    use super::Metadata;

    fn metadata(files: &[&str]) -> Metadata {
        serde_json::from_value(serde_json::json!({
            "id": "notes",
            "contract": "^1",
            "runtime": { "mode": "bundled" },
            "entry": files[0],
            "css": [],
            "windows": { "multi": true },
            "backgrounds": [],
            "accepts": [],
            "files": files,
        }))
        .unwrap()
    }

    /// A fresh build directory with `index.js`, and `outside.js` next to it.
    fn build_dir(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("stube-web-embed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dist")).unwrap();
        std::fs::write(root.join("dist/index.js"), "export {}").unwrap();
        std::fs::write(root.join("outside.js"), "secret").unwrap();
        root
    }

    #[test]
    fn accepts_listed_files_inside_the_build() {
        let root = build_dir("ok");
        assert_eq!(metadata(&["index.js"]).check(&root.join("dist")), Ok(()));
    }

    #[test]
    fn refuses_path_escape_and_duplicates() {
        let root = build_dir("escape");
        let dist = root.join("dist");
        let error = metadata(&["index.js", "../outside.js"])
            .check(&dist)
            .unwrap_err();
        assert!(error.contains("not a relative path"), "{error}");
        let error = metadata(&["index.js", "index.js"])
            .check(&dist)
            .unwrap_err();
        assert!(error.contains("listed twice"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_out_of_the_build() {
        let root = build_dir("symlink");
        let dist = root.join("dist");
        std::os::unix::fs::symlink(root.join("outside.js"), dist.join("leak.js")).unwrap();
        let error = metadata(&["index.js", "leak.js"]).check(&dist).unwrap_err();
        assert!(error.contains("resolves outside the build"), "{error}");
    }
}
