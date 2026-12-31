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

impl Guest for Module {
    fn tools() -> Vec<ToolSpec> {
        Vec::new()
    }
}

impl handler::Guest for Module {
    fn call_tool(_: &CallCtx, action: String, arguments: String) -> Result<String, Problem> {
        match action.as_str() {
            "echo" => Ok(arguments),
            "count" => Ok(CALLS.fetch_add(1, Ordering::Relaxed).to_string()),
            "discover" => records::discover()
                .map(|found| found.len().to_string())
                .map_err(|problem| Problem {
                    type_uri: problem.type_uri,
                    status: problem.status,
                    detail: None,
                }),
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
