//! `bundle!` against a fixture build and a missing one.
//!
//! The missing-build cases depend on `STUBE_WEB_REQUIRED`, which must reach the compiler,
//! so they compile in trybuild projects that a child process runs with the variable set
//! or removed. This crate itself compiles whatever the caller's environment holds.

use std::process::Command;
use std::sync::Mutex;

use stube_sdk::web::{BackgroundDecl, Runtime, WebBundle, WindowDefaults};

const BUILT: WebBundle = stube_web_embed::bundle!("tests/fixtures/dist");

/// Set in the child process that runs one trybuild case.
const CHILD: &str = "STUBE_WEB_EMBED_TEST_CHILD";

/// trybuild cases share one project directory; one child at a time.
static TRYBUILD: Mutex<()> = Mutex::new(());

#[test]
fn embeds_every_listed_file() {
    assert_eq!(BUILT.module, "notes");
    let meta = &BUILT.meta;
    assert!(meta.built);
    assert_eq!(meta.contract, "^1");
    assert_eq!(meta.runtime, Runtime::Shared { svelte: "5.38.0" });
    assert_eq!(meta.entry, "index-abc.js");
    assert_eq!(meta.css, ["index-abc.css"]);
    assert_eq!(
        meta.windows,
        WindowDefaults::new(true)
            .default_size(800, 600)
            .min_size(320, 240)
    );
    assert_eq!(
        meta.backgrounds,
        [BackgroundDecl::new("player", "mini-player", "Now playing").autostart(true)]
    );
    assert_eq!(meta.accepts, ["files/file"]);

    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dist");
    let paths: Vec<_> = BUILT.files.iter().map(|f| f.path).collect();
    assert_eq!(paths, ["chunk-def.js", "index-abc.css", "index-abc.js"]);
    for file in BUILT.files {
        let on_disk = std::fs::read(format!("{dir}/{}", file.path)).unwrap();
        assert_eq!(file.bytes, on_disk, "{}", file.path);
    }
    assert!(BUILT.file("stube-bundle.json").is_none());
}

#[test]
fn built_bundle_can_be_added_from_a_function() {
    // Modules call the macro inside `contribute`, outside a `const` item.
    fn contribute() -> WebBundle {
        stube_web_embed::bundle!("tests/fixtures/dist")
    }
    assert_eq!(contribute().files.len(), 3);
}

#[test]
fn missing_dist_yields_unbuilt_bundle() {
    let passed = in_child("missing_dist_yields_unbuilt_bundle", None, || {
        trybuild::TestCases::new().pass("tests/ui/missing_dist_unbuilt.rs");
    });
    assert!(passed.unwrap(), "the trybuild case failed in the child");
}

#[test]
fn missing_dist_fails_when_required() {
    let passed = in_child("missing_dist_fails_when_required", Some("1"), || {
        trybuild::TestCases::new().compile_fail("tests/ui/missing_dist_required.rs");
    });
    assert!(passed.unwrap(), "the trybuild case failed in the child");
}

/// Runs `case` in a child process of this test binary with `STUBE_WEB_REQUIRED` set to
/// `required` (or removed), without touching this process's environment. Whether the
/// child passed; in the child itself, runs `case` and reports `true`.
fn in_child(test: &str, required: Option<&str>, case: impl FnOnce()) -> std::io::Result<bool> {
    if std::env::var_os(CHILD).is_some() {
        case();
        return Ok(true);
    }
    let _one_at_a_time = TRYBUILD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut child = Command::new(std::env::current_exe()?);
    child.args([test, "--exact", "--nocapture"]).env(CHILD, "1");
    match required {
        Some(value) => child.env("STUBE_WEB_REQUIRED", value),
        None => child.env_remove("STUBE_WEB_REQUIRED"),
    };
    Ok(child.status()?.success())
}
