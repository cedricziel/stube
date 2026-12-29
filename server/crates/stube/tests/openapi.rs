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

/// Path parameters that name something other than an object: a module, a month, a
/// configuration key, a content hash, a download address.
const NOT_AN_ID: [(&str, &str); 16] = [
    ("/api/contacts/v1/cards/{name}", "name"),
    ("/api/contacts/v1/cards/{name}/photo", "name"),
    ("/api/contacts/v1/cards/{name}/move", "name"),
    ("/api/photos/v1/downloads/{token}", "token"),
    ("/api/photos/v1/assets/{id}/thumbnail/{variant}", "variant"),
    ("/api/photos/v1/timeline/buckets/{key}", "key"),
    ("/api/v1/admin/files/mount-roots/{root}/folders", "root"),
    ("/api/v1/admin/files/mounts/{id}", "id"),
    ("/api/v1/admin/files/mounts/{id}/confirm", "id"),
    ("/api/v1/admin/files/mounts/{id}/households", "id"),
    ("/api/v1/blobs/{blake3}", "blake3"),
    ("/api/v1/household/modules/{id}", "id"),
    ("/api/v1/household/modules/{id}/data", "id"),
    ("/api/v1/settings/{module}", "module"),
    ("/api/v1/settings/{module}/account", "module"),
    ("/api/v1/settings/{module}/household", "module"),
];

/// A client that sends the UUID where the full ID is expected gets a 404 that looks like
/// a missing object, so every path says which form it takes.
#[test]
fn every_path_id_states_its_form() {
    let output = Command::new(env!("CARGO_BIN_EXE_stube"))
        .arg("openapi")
        .env_clear()
        .output()
        .unwrap();
    let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut unclear = Vec::new();
    for (path, item) in document["paths"].as_object().unwrap() {
        let names = path
            .split('/')
            .filter_map(|part| part.strip_prefix('{')?.strip_suffix('}'));
        for name in names {
            for (method, operation) in item.as_object().unwrap() {
                let description = operation["parameters"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|parameter| parameter["in"] == "path" && parameter["name"] == name)
                    .and_then(|parameter| parameter["description"].as_str());
                let clear = description.is_some_and(|text| {
                    NOT_AN_ID.contains(&(path.as_str(), name))
                        || name == "upload_id"
                        || text.contains("UUID")
                });
                if !clear {
                    unclear.push(format!("{method} {path} {{{name}}}: {description:?}"));
                }
            }
        }
    }
    assert!(unclear.is_empty(), "{unclear:#?}");
}

/// A generated client types an operation without a success answer as one that returns
/// nothing, so its caller cannot read what the server sent.
#[test]
fn every_core_and_files_operation_describes_its_success() {
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![Box::new(stube_files::Files::default())];
    let document: serde_json::Value =
        serde_json::from_str(&stube::server::openapi_document(modules, "0.0.0").unwrap()).unwrap();
    let mut missing = Vec::new();
    for (path, item) in document["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let described = operation["responses"]
                .as_object()
                .is_some_and(|all| all.keys().any(|status| status.starts_with('2')));
            if !described {
                missing.push(format!("{} {path}", method.to_uppercase()));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

/// A generator names a method after the operation, so two of one name become one.
#[test]
fn every_operation_has_a_name_of_its_own() {
    let document =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../openapi.json"))
            .unwrap();
    let document: serde_json::Value = serde_json::from_str(&document).unwrap();

    let mut names = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for (path, item) in document["paths"].as_object().unwrap() {
        for operation in item.as_object().unwrap().values() {
            if let Some(name) = operation["operationId"].as_str() {
                names.entry(name).or_default().push(path);
            }
        }
    }
    names.retain(|_, paths| paths.len() > 1);
    assert!(names.is_empty(), "used more than once: {names:#?}");
}
