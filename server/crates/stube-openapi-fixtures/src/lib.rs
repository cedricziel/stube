//! Representative `utoipa` schemas that pin the shapes the Dart generator supports.
#![expect(
    dead_code,
    reason = "the fixture types exist only so `utoipa` can describe their shapes"
)]
//!
//! The committed fixture, `clients/tools/stube_api_gen/test/fixtures/utoipa.json`, is
//! generated from these types by `make openapi`, so a `utoipa` upgrade that changes a
//! shape fails CI until the generator handles it (api-gateway design §14).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::openapi::Components;
use utoipa::{PartialSchema, ToSchema};

/// A nullable reference (`oneOf` of `null` and a `$ref`).
#[derive(Serialize, ToSchema)]
struct Folder {
    id: String,
    name: String,
    parent: Option<FolderParent>,
    owner: Option<String>,
    size: Option<i64>,
    tags: Vec<String>,
    #[schema(format = "date-time")]
    created_at: String,
    kind: FolderKind,
    entry: Option<Entry>,
    upload: Option<Upload>,
    counts: BTreeMap<String, i64>,
}

/// The target of [`Folder::parent`], a `$ref` beside `null`.
#[derive(Serialize, ToSchema)]
struct FolderParent {
    id: String,
}

/// A string enum.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum FolderKind {
    Folder,
    File,
}

/// An externally tagged enum: a `oneOf` of single-property objects.
#[derive(Serialize, ToSchema)]
enum Entry {
    Created { id: String },
    Deleted { id: String },
}

/// An internally tagged enum: a discriminator and a constant tag property.
#[derive(Serialize, ToSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Upload {
    Pending { offset: i64 },
    Done,
}

/// Untagged `oneOf` of distinct primitives.
#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum IdOrName {
    Id(i64),
    Name(String),
}

/// `allOf` of references with disjoint properties.
#[derive(Serialize, ToSchema)]
struct Named {
    name: String,
}

/// The second half of [`TaggedThing`]'s `allOf`.
#[derive(Serialize, ToSchema)]
struct Timestamped {
    created_at: String,
}

/// A flattened struct emitted as `allOf` of references.
#[derive(Serialize, ToSchema)]
struct TaggedThing {
    #[serde(flatten)]
    named: Named,
    #[serde(flatten)]
    stamped: Timestamped,
    extra: String,
}

/// The `{items, next_cursor}` page shape.
#[derive(Serialize, ToSchema)]
struct FolderPage {
    items: Vec<Folder>,
    next_cursor: Option<String>,
}

/// Every fixture type's schema, including the ones reachable through a field.
fn components() -> Components {
    let mut components = Components::new();
    let mut schemas = Vec::new();
    Folder::schemas(&mut schemas);
    FolderParent::schemas(&mut schemas);
    FolderKind::schemas(&mut schemas);
    Entry::schemas(&mut schemas);
    Upload::schemas(&mut schemas);
    IdOrName::schemas(&mut schemas);
    Named::schemas(&mut schemas);
    Timestamped::schemas(&mut schemas);
    TaggedThing::schemas(&mut schemas);
    FolderPage::schemas(&mut schemas);
    for name in [
        "Folder",
        "FolderParent",
        "FolderKind",
        "Entry",
        "Upload",
        "IdOrName",
        "Named",
        "Timestamped",
        "TaggedThing",
        "FolderPage",
    ] {
        schemas.push((name.to_owned(), schema_for(name)));
    }
    for (name, schema) in schemas {
        components.schemas.insert(name, schema);
    }
    components
}

/// The schema `name` declares.
fn schema_for(name: &str) -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
    match name {
        "Folder" => Folder::schema(),
        "FolderParent" => FolderParent::schema(),
        "FolderKind" => FolderKind::schema(),
        "Entry" => Entry::schema(),
        "Upload" => Upload::schema(),
        "IdOrName" => IdOrName::schema(),
        "Named" => Named::schema(),
        "Timestamped" => Timestamped::schema(),
        "TaggedThing" => TaggedThing::schema(),
        "FolderPage" => FolderPage::schema(),
        other => unreachable!("no fixture type `{other}`"),
    }
}

/// The fixture document the Dart generator reads in its tests.
#[must_use]
pub fn document() -> Value {
    json!({
        "openapi": "3.1.0",
        "info": {"title": "utoipa fixtures", "version": "0.0.0"},
        "paths": {},
        "components": components(),
    })
}

/// Where the committed fixture lives.
#[must_use]
pub fn fixture_path() -> std::path::PathBuf {
    if let Ok(path) = std::env::var("STUBE_OPENAPI_FIXTURE") {
        return path.into();
    }
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../clients/tools/stube_api_gen/test/fixtures/utoipa.json")
}

/// The fixture's bytes, pretty JSON with a trailing newline.
#[must_use]
pub fn fixture_text() -> String {
    let mut text = serde_json::to_string_pretty(&document())
        .unwrap_or_else(|_| unreachable!("a `serde_json::Value` always serializes"));
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{fixture_path, fixture_text};

    #[test]
    fn fixture_is_up_to_date() {
        let committed = fs::read_to_string(fixture_path()).unwrap_or_default();

        assert_eq!(
            committed,
            fixture_text(),
            "run `make openapi` to refresh the committed fixture"
        );
    }

    #[test]
    #[ignore = "writes the committed fixture, through `make openapi`"]
    fn write_fixture() {
        let path = fixture_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, fixture_text()).unwrap();
    }
}
