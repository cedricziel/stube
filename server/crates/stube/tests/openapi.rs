//! `stube openapi` prints the document without configuration, a database or a listener.

use std::process::Command;

#[test]
fn cli_runs_without_database_or_config() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_stube"))
        .arg("openapi")
        .current_dir(dir.path())
        .env_clear()
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(document["info"]["version"], "0.0.0-dev");
    assert!(document["paths"].is_object(), "{document:#}");
}
