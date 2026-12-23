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

#[test]
fn authz_paths_present() {
    let modules: Vec<Box<dyn stube_sdk::Module>> = Vec::new();
    let document: serde_json::Value =
        serde_json::from_str(&stube::server::openapi_document(modules, "0.0.0").unwrap()).unwrap();

    let paths = &document["paths"];
    assert!(
        paths["/api/v1/authz/check"]["post"].is_object(),
        "the check operation is documented: {paths:#}"
    );
    assert!(
        paths["/api/v1/authz/audit"]["get"].is_object(),
        "the audit operation is documented: {paths:#}"
    );
    let schemas = &document["components"]["schemas"];
    for schema in ["CheckRequest", "CheckResponse", "AuditItem", "AuditPage"] {
        assert!(
            schemas[schema].is_object(),
            "`{schema}` is registered: {schemas:#}"
        );
    }
}

#[test]
fn module_purge_documents_its_refusals() {
    let modules: Vec<Box<dyn stube_sdk::Module>> = Vec::new();
    let document: serde_json::Value =
        serde_json::from_str(&stube::server::openapi_document(modules, "0.0.0").unwrap()).unwrap();

    let responses =
        &document["paths"]["/api/v1/household/modules/{id}/data"]["delete"]["responses"];
    for status in ["202", "404", "409"] {
        assert!(
            responses[status].is_object(),
            "`{status}` is documented: {responses:#}"
        );
    }
}

#[test]
fn module_toggle_documents_its_refusals() {
    let modules: Vec<Box<dyn stube_sdk::Module>> = Vec::new();
    let document: serde_json::Value =
        serde_json::from_str(&stube::server::openapi_document(modules, "0.0.0").unwrap()).unwrap();

    let responses = &document["paths"]["/api/v1/household/modules/{id}"]["put"]["responses"];
    for status in ["200", "404", "409"] {
        assert!(
            responses[status].is_object(),
            "`{status}` is documented: {responses:#}"
        );
    }
}
