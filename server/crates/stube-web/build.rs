//! Embeds the shell build (`web/shell/dist`, from `pnpm --filter @stube/shell build`).
//!
//! Writes `$OUT_DIR/shell.rs` with `FILES`: every file of the build as `include_bytes!`, or
//! `None` when the shell was not built, so Rust-only builds need no Node. With
//! `STUBE_WEB_REQUIRED=1` (the release pipeline) a missing build fails the build instead.
//! Also writes `$OUT_DIR/shell_svelte.rs`, the Svelte version of the shared runtime
//! (`stube-shell.json` of the build, or the workspace's shared specifiers without one).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Prints a Cargo build-script instruction.
fn instruction(line: &str) {
    println!("cargo::{line}");
}

#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a build script reports failure by panicking"
)]
fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let shell = manifest.join("../../../web/shell");
    let dist = shell.join("dist");
    instruction("rerun-if-env-changed=STUBE_WEB_REQUIRED");

    let mut out = String::new();
    if dist.join("index.html").is_file() {
        instruction(&format!("rerun-if-changed={}", dist.display()));
        let mut files = Vec::new();
        walk(&dist, &dist, &mut files);
        files.sort();
        out.push_str("pub(crate) static FILES: Option<&[(&str, &[u8])]> = Some(&[\n");
        for (path, absolute) in files {
            writeln!(out, "    ({path:?}, include_bytes!({absolute:?})),").expect("in memory");
        }
        out.push_str("]);\n");
    } else {
        assert!(
            std::env::var_os("STUBE_WEB_REQUIRED").is_none_or(|v| v != "1"),
            "the web shell `{}` is not built and STUBE_WEB_REQUIRED=1; build it with `make web`",
            dist.display()
        );
        // Cargo reruns a build script on every build for a missing path; watch the parent.
        instruction(&format!("rerun-if-changed={}", shell.display()));
        out.push_str("pub(crate) static FILES: Option<&[(&str, &[u8])]> = None;\n");
    }
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by Cargo"));
    std::fs::write(out_dir.join("shell.rs"), out).expect("OUT_DIR is writable");

    // The Svelte version of the embedded runtime, for the bundle validator: from the shell
    // build when there is one, so a stale build cannot pass for a newer Svelte; else the
    // version the workspace would build.
    let source = if dist.join("index.html").is_file() {
        dist.join("stube-shell.json")
    } else {
        manifest.join("../../../web/packages/sdk/shared-specifiers.json")
    };
    instruction(&format!("rerun-if-changed={}", source.display()));
    let list = std::fs::read_to_string(&source).unwrap_or_else(|e| {
        panic!(
            "{} is unreadable ({e}); rebuild the shell",
            source.display()
        )
    });
    let svelte = svelte_version(&list)
        .unwrap_or_else(|| panic!("{} names no Svelte version", source.display()));
    std::fs::write(out_dir.join("shell_svelte.rs"), format!("{svelte:?}"))
        .expect("OUT_DIR is writable");
}

/// The value of the top-level `"svelte": "<version>"` member.
fn svelte_version(list: &str) -> Option<&str> {
    let rest = list.split_once("\"svelte\":")?.1.trim_start();
    let version = rest.strip_prefix('"')?.split_once('"')?.0;
    version
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .then_some(version)
}

/// Every regular file under `dir` as (path relative to `root` with `/`, absolute path).
/// Symlinks are refused, so nothing outside the build is embedded.
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a build script reports failure by panicking"
)]
fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).expect("the shell build is readable") {
        let path = entry.expect("the shell build is readable").path();
        let kind = std::fs::symlink_metadata(&path).expect("the shell build is readable");
        if kind.is_symlink() {
            panic!("the shell build contains a symlink: {}", path.display());
        } else if kind.is_dir() {
            walk(root, &path, files);
        } else {
            let relative = path.strip_prefix(root).expect("below the root");
            let parts: Vec<&str> = relative
                .components()
                .map(|c| c.as_os_str().to_str().expect("UTF-8 file names"))
                .collect();
            let absolute = path.to_str().expect("a UTF-8 path").to_owned();
            files.push((parts.join("/"), absolute));
        }
    }
}
