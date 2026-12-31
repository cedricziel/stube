//! A Stube module that keeps track of things and where they are.
//!
//! Stube calls [`Guest::tools`] once at startup, then [`handler::Guest::call_tool`] for each
//! request. Every call runs in a new instance: keep data in Records, not in statics.

use exports::stube::core::guest::{Guest, ToolSpec};
use exports::stube::core::mcp_handler::{
    self as handler, CallCtx, Confirmation, Problem, PromptMessage, ResourceContents,
};
use serde::Deserialize;
use serde_json::{Value, json};
use stube::core::mcp_types::{Exposure, OutputTrust, ToolAnnotations};
use stube::core::records::{self, CellValue, FieldKind, QueryOptions, Row, SchemaChange};

wit_bindgen::generate!({ world: "wasm-module", path: "wit" });

const NAME: &str = "Name";
const PLACE: &str = "Place";

struct Inventory;

export!(Inventory);

#[derive(Deserialize)]
struct NewInventory {
    title: String,
}

#[derive(Deserialize)]
struct NewItem {
    inventory: String,
    name: String,
    place: String,
}

#[derive(Deserialize)]
struct Search {
    inventory: String,
    name: Option<String>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
struct OldItem {
    inventory: String,
    id: String,
    revision: i64,
}

fn create_inventory(input: NewInventory) -> Result<Value, Problem> {
    let made = records::create(&input.title)?;
    Fields::add_missing(&made)?;
    let now = made.describe()?;
    Ok(json!({"id": now.id, "title": now.title}))
}

fn list_inventories() -> Result<Value, Problem> {
    let found = records::discover()?;
    let found = found
        .iter()
        .map(|one| json!({"id": one.id, "title": one.title}));
    Ok(json!({"inventories": found.collect::<Vec<_>>()}))
}

fn add_item(input: NewItem) -> Result<Value, Problem> {
    let inventory = records::open(&input.inventory)?;
    let fields = Fields::add_missing(&inventory)?;
    let row = inventory.insert(&[
        (fields.name.clone(), CellValue::Text(input.name)),
        (fields.place.clone(), CellValue::Text(input.place)),
    ])?;
    Ok(fields.item(&row))
}

fn find_items(input: Search) -> Result<Value, Problem> {
    let inventory = records::open(&input.inventory)?;
    let Some(fields) = Fields::of(&inventory)? else {
        return Ok(json!({"items": [], "next_cursor": null}));
    };
    let page = inventory.query(&QueryOptions {
        filter: input
            .name
            .map(|name| (fields.name.clone(), CellValue::Text(name))),
        sort_field: Some(fields.name.clone()),
        descending: false,
        limit: None,
        cursor: input.cursor,
    })?;
    let items: Vec<_> = page.items.iter().map(|row| fields.item(row)).collect();
    Ok(json!({"items": items, "next_cursor": page.next_cursor}))
}

fn remove_item(input: OldItem) -> Result<Value, Problem> {
    let gone = records::open(&input.inventory)?.delete(&input.id, input.revision)?;
    Ok(json!({"id": gone.id}))
}

/// The IDs of the two fields. No action renames a field, so their names identify them.
struct Fields {
    name: String,
    place: String,
}

impl Fields {
    /// `None` while a field is missing.
    fn of(inventory: &records::Collection) -> Result<Option<Self>, Problem> {
        let fields = inventory.describe()?.fields;
        let id = |name| {
            let field = fields.iter().find(|field| field.name == name);
            field.map(|field| field.id.clone())
        };
        Ok(id(NAME)
            .zip(id(PLACE))
            .map(|(name, place)| Self { name, place }))
    }

    /// Each change to Records is saved at once, so a call that fails halfway leaves the first
    /// ones behind. The owner completes the inventory by adding an item: only they may add fields.
    fn add_missing(inventory: &records::Collection) -> Result<Self, Problem> {
        let mut now = inventory.describe()?;
        for name in [NAME, PLACE] {
            if now.fields.iter().all(|field| field.name != name) {
                let field = SchemaChange::Add((name.to_owned(), FieldKind::Text));
                now = inventory.alter(now.revision, &field)?;
            }
        }
        Self::of(inventory)?.ok_or_else(not_found)
    }

    fn item(&self, row: &Row) -> Value {
        let text = |field: &String| {
            row.cells.iter().find_map(|(id, cell)| match cell {
                CellValue::Text(text) if id == field => Some(text),
                _ => None,
            })
        };
        json!({
            "id": row.id,
            "revision": row.revision,
            "name": text(&self.name),
            "place": text(&self.place),
        })
    }
}

/// What an action does to the data. Stube refuses a change that goes beyond it.
#[derive(Clone, Copy, PartialEq)]
enum Effect {
    Reads,
    Changes,
    Deletes,
}

/// `optional` names the properties that a caller may leave out.
fn tool(
    action: &str,
    title: &str,
    description: &str,
    effect: Effect,
    properties: Value,
    optional: &[&str],
) -> ToolSpec {
    let required: Vec<_> = properties
        .as_object()
        .into_iter()
        .flat_map(|properties| properties.keys())
        .filter(|name| !optional.contains(&name.as_str()))
        .collect();
    let input = json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": properties,
    });
    ToolSpec {
        action: action.to_owned(),
        title: title.to_owned(),
        title_in: Vec::new(),
        description: description.to_owned(),
        input_schema: input.to_string(),
        output_schema: json!({"type": "object"}).to_string(),
        annotations: ToolAnnotations {
            read_only: effect == Effect::Reads,
            destructive: effect == Effect::Deletes,
            idempotent: effect == Effect::Reads,
            open_world: false,
        },
        exposure: match effect {
            Effect::Deletes => Exposure::DeletesData,
            _ => Exposure::Internal,
        },
        // Stube decides the rest itself for a module from outside.
        output_trust: OutputTrust::UserControlled,
        always_confirm: false,
        may_always_confirm: None,
        may_always_confirm_in: Vec::new(),
        transactional_replay: false,
        extra_scopes: Vec::new(),
        rest_counterpart: None,
    }
}

impl Guest for Inventory {
    fn tools() -> Vec<ToolSpec> {
        let text = json!({"type": "string", "minLength": 1, "maxLength": 200});
        // Records takes titles of up to 256 bytes, and a character has at most four.
        let title = json!({"type": "string", "minLength": 1, "maxLength": 64});
        let id = json!({"type": "string"});
        vec![
            tool(
                "create_inventory",
                "Create an inventory",
                "Creates an empty inventory that only you can see.",
                Effect::Changes,
                json!({"title": title}),
                &[],
            ),
            tool(
                "list_inventories",
                "List inventories",
                "Lists the inventories that you can see.",
                Effect::Reads,
                json!({}),
                &[],
            ),
            tool(
                "add_item",
                "Add an item",
                "Adds a thing and where it is kept.",
                Effect::Changes,
                json!({"inventory": id, "name": text, "place": text}),
                &[],
            ),
            tool(
                "find_items",
                "Find items",
                "Lists the items of an inventory, or those with exactly this name.",
                Effect::Reads,
                json!({"inventory": id, "name": text, "cursor": id}),
                &["name", "cursor"],
            ),
            tool(
                "remove_item",
                "Remove an item",
                "Deletes an item for everyone. Pass the revision that you last saw.",
                Effect::Deletes,
                json!({"inventory": id, "id": id, "revision": {"type": "integer"}}),
                &[],
            ),
        ]
    }
}

impl handler::Guest for Inventory {
    fn call_tool(_: &CallCtx, action: String, arguments: String) -> Result<String, Problem> {
        let answer = match action.as_str() {
            "create_inventory" => create_inventory(read(&arguments)?),
            "list_inventories" => list_inventories(),
            "add_item" => add_item(read(&arguments)?),
            "find_items" => find_items(read(&arguments)?),
            "remove_item" => remove_item(read(&arguments)?),
            _ => Err(not_found()),
        };
        answer.map(|answer| answer.to_string())
    }

    fn call_target(_: &CallCtx, _: String, _: String) -> Option<String> {
        None
    }

    fn call_confirmation(_: &CallCtx, _: String, _: String) -> Confirmation {
        Confirmation::AsTool
    }

    fn read_resource(_: &CallCtx, _: String) -> Result<ResourceContents, Problem> {
        Err(not_found())
    }

    fn get_prompt(
        _: &CallCtx,
        _: String,
        _: Vec<(String, String)>,
    ) -> Result<Vec<PromptMessage>, Problem> {
        Err(not_found())
    }
}

/// Stube has checked the arguments against the schema of the action.
fn read<T: for<'a> Deserialize<'a>>(arguments: &str) -> Result<T, Problem> {
    serde_json::from_str(arguments).map_err(|_| problem("validation", 400))
}

fn not_found() -> Problem {
    problem("not-found", 404)
}

fn problem(kind: &str, status: u16) -> Problem {
    Problem {
        type_uri: format!("urn:stube:problem:{kind}"),
        status,
        detail: None,
    }
}

impl From<records::Problem> for Problem {
    fn from(problem: records::Problem) -> Self {
        Self {
            type_uri: problem.type_uri,
            status: problem.status,
            detail: None,
        }
    }
}
