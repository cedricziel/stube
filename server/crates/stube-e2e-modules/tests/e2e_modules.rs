//! The fixture modules reach the server only through its `e2e` feature, which no release
//! build may enable.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

use std::process::Command;

use serde_json::Value;

/// The `stube` package from `cargo metadata`.
fn server_package() -> Value {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "stube")
        .unwrap()
        .clone()
}

/// The features `feature` turns on, transitively, within the `stube` package.
fn enabled_by(package: &Value, feature: &str) -> Vec<String> {
    let mut seen = vec![feature.to_owned()];
    let mut i = 0;
    while let Some(current) = seen.get(i).cloned() {
        for item in package["features"][&current]
            .as_array()
            .into_iter()
            .flatten()
        {
            let item = item.as_str().unwrap().to_owned();
            if !seen.contains(&item) {
                seen.push(item);
            }
        }
        i += 1;
    }
    seen
}

#[test]
fn release_profile_excludes_e2e_modules() {
    let server = server_package();

    let dependency = server["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "stube-e2e-modules")
        .expect("the server depends on the fixture modules behind its `e2e` feature");
    assert_eq!(dependency["optional"], true, "{dependency}");
    assert_eq!(dependency["kind"], Value::Null, "{dependency}");

    assert!(
        enabled_by(&server, "e2e").contains(&"dep:stube-e2e-modules".to_owned()),
        "{}",
        server["features"]
    );
    assert!(
        !enabled_by(&server, "default")
            .iter()
            .any(|f| f == "e2e" || f.contains("stube-e2e-modules")),
        "default features must not include the fixture modules: {}",
        server["features"]
    );

    // An optimised build with the feature fails to compile.
    let main = concat!(env!("CARGO_MANIFEST_DIR"), "/../stube/src/main.rs");
    let source = std::fs::read_to_string(main).unwrap();
    assert!(
        source.contains(r#"#[cfg(all(feature = "e2e", not(debug_assertions)))]"#)
            && source.contains("compile_error!"),
        "{main} must refuse the `e2e` feature without debug assertions"
    );
}
