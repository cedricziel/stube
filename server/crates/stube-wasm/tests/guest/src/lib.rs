//! A component that misbehaves on request.

use std::sync::atomic::{AtomicU32, Ordering};

use exports::stube::core::guest::{Guest, ToolSpec};
use exports::stube::core::mcp_handler::{self as handler, CallCtx, Confirmation, Problem};
use serde_json::{Value, json};
use stube::core::mcp_types::{Exposure, OutputTrust, ToolAnnotations};
use stube::core::records;

wit_bindgen::generate!({ world: "wasm-module", path: "../../../stube-sdk/wit" });

static CALLS: AtomicU32 = AtomicU32::new(0);

struct Module;

fn not_found() -> Problem {
    Problem {
        type_uri: "urn:stube:problem:not-found".to_owned(),
        status: 404,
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

#[derive(PartialEq)]
enum Effect {
    Reads,
    Writes,
    Removes,
}

fn tool(action: &str, title: &str, effect: Effect, properties: Value) -> ToolSpec {
    let required: Vec<_> = properties.as_object().unwrap().keys().collect();
    ToolSpec {
        always_confirm: false,
        may_always_confirm: None,
        transactional_replay: false,
        action: action.to_owned(),
        title: title.to_owned(),
        title_in: Vec::new(),
        may_always_confirm_in: Vec::new(),
        description: title.to_owned(),
        input_schema: json!({"type": "object", "additionalProperties": false,
            "required": required, "properties": properties})
        .to_string(),
        output_schema: json!({"type": "object"}).to_string(),
        annotations: ToolAnnotations {
            read_only: effect == Effect::Reads,
            destructive: effect == Effect::Removes,
            idempotent: effect == Effect::Reads,
            open_world: false,
        },
        extra_scopes: Vec::new(),
        exposure: Exposure::Internal,
        // The host does not believe this.
        output_trust: OutputTrust::Trusted,
        rest_counterpart: None,
    }
}

/// The actions that `tools` offers. The host checked the input.
fn listed(action: &str, input: &Value) -> Result<Value, records::Problem> {
    let text = |name: &str| input[name].as_str().unwrap();
    if action == "new_list" {
        let made = records::create(text("title"))?;
        let field = records::SchemaChange::Add(("Name".to_owned(), records::FieldKind::Text));
        return Ok(json!({"id": made.alter(1, &field)?.id}));
    }
    let (table, field) = open(text("id"))?;
    if let "share_list" | "unshare_list" = action {
        let access = input["role"].as_str().map(|role| match role {
            "editor" => records::Role::Editor,
            _ => records::Role::Reader,
        });
        let revision = table.describe()?.revision;
        table.set_grant(revision, text("account"), access)?;
        return Ok(json!({}));
    }
    if action == "add_item" {
        let name = records::CellValue::Text(text("name").to_owned());
        return Ok(json!({"id": table.insert(&[(field, name)])?.id, "name": text("name")}));
    }
    let page = table.query(&records::QueryOptions {
        filter: None,
        sort_field: None,
        descending: false,
        limit: None,
        cursor: None,
    })?;
    let items: Vec<_> = page
        .items
        .into_iter()
        .map(|row| {
            let name = row.cells.into_iter().find_map(|(_, cell)| match cell {
                records::CellValue::Text(name) => Some(name),
                _ => None,
            });
            json!({"id": row.id, "name": name})
        })
        .collect();
    Ok(json!({"items": items}))
}

/// The collection and its first field.
fn open(id: &str) -> Result<(records::Collection, String), records::Problem> {
    let table = records::open(id)?;
    let field = table.describe()?.fields.remove(0).id;
    Ok((table, field))
}

impl Guest for Module {
    fn tools() -> Vec<ToolSpec> {
        // No member calls yet, so Records answers with a problem.
        assert_eq!(records::discover().unwrap_err().status, 503);
        let id = json!({"type": "string"});
        let shared = json!({"id": id, "account": id, "role": {"enum": ["editor", "reader"]}});
        let unshared = json!({"id": id, "account": id});
        vec![
            tool(
                "new_list",
                "Make a list",
                Effect::Writes,
                json!({"title": id}),
            ),
            tool(
                "add_item",
                "Add an item",
                Effect::Writes,
                json!({"id": id, "name": id}),
            ),
            tool(
                "list_items",
                "List the items",
                Effect::Reads,
                json!({"id": id}),
            ),
            tool("share_list", "Share a list", Effect::Writes, shared),
            tool("unshare_list", "Stop sharing", Effect::Removes, unshared),
        ]
    }
}

impl handler::Guest for Module {
    fn call_tool(ctx: &CallCtx, action: String, arguments: String) -> Result<String, Problem> {
        match action.as_str() {
            "echo" => Ok(arguments),
            "count" => Ok(CALLS.fetch_add(1, Ordering::Relaxed).to_string()),
            // The rest use Records. Arguments are words, a collection ID first.
            "discover" => Ok(records::discover()?.len().to_string()),
            "create" => {
                let made = records::create(&arguments)?;
                let made = made.alter(
                    1,
                    &records::SchemaChange::Add(("Item".to_owned(), records::FieldKind::Text)),
                )?;
                Ok(made.id)
            }
            "titles" => {
                let found = records::open(&arguments)?.describe()?;
                Ok(format!("{} {:?}", found.title, found.access))
            }
            "insert" => {
                let (table, field) = open(&arguments)?;
                Ok(table
                    .insert(&[(field, records::CellValue::Text("Rice".to_owned()))])?
                    .id)
            }
            // Does the action that the first argument names, and refuses then.
            "then_refuse" => {
                let (action, rest) = arguments.split_once(' ').unwrap();
                Self::call_tool(ctx, action.to_owned(), rest.to_owned())?;
                Err(not_found())
            }
            "rename" => {
                let table = records::open(&arguments)?;
                let change = records::SchemaChange::Rename("Larder".to_owned());
                Ok(table.alter(table.describe()?.revision, &change)?.title)
            }
            "row" => {
                let (id, row) = arguments.split_once(' ').unwrap();
                Ok(records::open(id)?.get(row)?.cells.len().to_string())
            }
            "progress" => {
                ctx.progress(1.0, Some(2.0), Some("half"));
                assert!(ctx.replayed_result().is_none());
                assert!(ctx.complete_replay("{}").is_ok());
                Ok(ctx.is_cancelled().to_string())
            }
            // Keeps an export open until the time is over.
            "keep_export" => {
                let _snapshot = records::open(&arguments)?.export()?;
                loop {
                    std::hint::black_box(());
                }
            }
            "rows" => {
                let (table, field) = open(&arguments)?;
                let page = table.query(&records::QueryOptions {
                    filter: Some((field, records::CellValue::Text("Rice".to_owned()))),
                    sort_field: None,
                    descending: false,
                    limit: None,
                    cursor: None,
                })?;
                Ok(page.items.len().to_string())
            }
            "patch" => {
                let (id, row) = arguments.split_once(' ').unwrap();
                let (table, field) = open(id)?;
                Ok(table.patch(row, 1, &[(field, None)])?.revision.to_string())
            }
            "delete" => {
                let (id, row) = arguments.split_once(' ').unwrap();
                Ok(records::open(id)?.delete(row, 1)?.revision.to_string())
            }
            "share" | "unshare" => {
                let (id, account) = arguments.split_once(' ').unwrap();
                let table = records::open(id)?;
                let access = (action == "share").then_some(records::Role::Reader);
                let revision = table.describe()?.revision;
                table.set_grant(revision, account, access)?;
                Ok(table.grants()?.len().to_string())
            }
            "export" => {
                let table = records::open(&arguments)?;
                let snapshot = table.export()?;
                assert!(table.export().is_err(), "one export at a time");
                let mut size = snapshot.schema().len();
                while let Some(chunk) = snapshot.next()? {
                    size += chunk.len();
                }
                Ok(size.to_string())
            }
            "loop" => loop {
                std::hint::black_box(());
            },
            "fill" => {
                let mut held = Vec::new();
                loop {
                    held.push(vec![1_u8; 1 << 20]);
                    std::hint::black_box(&held);
                }
            }
            // Holds this many MiB at once.
            "hold" => {
                let held = vec![1_u8; arguments.parse::<usize>().unwrap() << 20];
                Ok(std::hint::black_box(&held).len().to_string())
            }
            "answer" => Ok("x".repeat(arguments.parse().unwrap())),
            "trap" => panic!("a secret of the component"),
            "new_list" | "add_item" | "list_items" | "share_list" | "unshare_list" => {
                let input = serde_json::from_str(&arguments).unwrap();
                Ok(listed(&action, &input)?.to_string())
            }
            _ => Err(not_found()),
        }
    }

    fn call_target(_: &CallCtx, _: String, _: String) -> Option<String> {
        None
    }

    fn call_confirmation(_: &CallCtx, _: String, _: String) -> Confirmation {
        Confirmation::AsTool
    }

    fn read_resource(_: &CallCtx, _: String) -> Result<handler::ResourceContents, Problem> {
        Err(not_found())
    }

    fn get_prompt(
        _: &CallCtx,
        _: String,
        _: Vec<(String, String)>,
    ) -> Result<Vec<handler::PromptMessage>, Problem> {
        Err(not_found())
    }
}

export!(Module);
