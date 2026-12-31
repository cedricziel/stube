//! A component that misbehaves on request.

use std::sync::atomic::{AtomicU32, Ordering};

use exports::stube::core::guest::{Guest, ToolSpec};
use exports::stube::core::mcp_handler::{self as handler, CallCtx, Confirmation, Problem};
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

/// The collection and its first field.
fn open(id: &str) -> Result<(records::Collection, String), records::Problem> {
    let table = records::open(id)?;
    let field = table.describe()?.fields.remove(0).id;
    Ok((table, field))
}

impl Guest for Module {
    fn tools() -> Vec<ToolSpec> {
        Vec::new()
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
