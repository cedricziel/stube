//! The schemas of every tool on a whole server (mcp-host design D3): clients get output
//! schemas that allow new fields, while `parity::answers` holds the answers to closed ones.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "helpers the calendar tests use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::collections::BTreeSet;

use parity::{Fixture, answers};
use serde_json::Value;

/// Where `schema` forbids fields it does not name.
fn closed(at: &str, schema: &Value, found: &mut Vec<String>) {
    match schema {
        Value::Object(keywords) => {
            for (keyword, value) in keywords {
                let closes = ["additionalProperties", "unevaluatedProperties"]
                    .contains(&keyword.as_str())
                    && *value == Value::Bool(false);
                if closes {
                    found.push(at.to_owned());
                }
                closed(&format!("{at}/{keyword}"), value, found);
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                closed(&format!("{at}/{index}"), value, found);
            }
        }
        _ => {}
    }
}

/// Where `schema` names the fields of an object and still allows others.
fn open(at: &str, schema: &Value, found: &mut Vec<String>) {
    match schema {
        Value::Object(keywords) => {
            let object = keywords.get("type").is_some_and(|kind| {
                kind == "object"
                    || kind
                        .as_array()
                        .is_some_and(|k| k.contains(&"object".into()))
            });
            if object
                && keywords.contains_key("properties")
                && !keywords.contains_key("additionalProperties")
                && !keywords.contains_key("unevaluatedProperties")
            {
                found.push(at.to_owned());
            }
            for (keyword, value) in keywords {
                open(&format!("{at}/{keyword}"), value, found);
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                open(&format!("{at}/{index}"), value, found);
            }
        }
        _ => {}
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clients_get_open_answers_and_closed_arguments() {
    let env: Vec<_> = photos_tools::startup_env().collect();
    let env: Vec<_> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let f = Fixture::with_modules_and_env(answers::modules(), &env).await;
    household::enable(&f, f.home).await;
    let scopes = "core:read core:write core:admin calendar:read calendar:write \
                  contacts:read contacts:write files:read files:write music:read music:write \
                  photos:read photos:write tasks:read tasks:write";
    let token = f.token_for(f.account, "agent", scopes, "/mcp");
    let reply = f.mcp_list(&token);
    let tools = reply.body["result"]["tools"].as_array().unwrap();

    let listed: BTreeSet<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    let missing: Vec<_> = answers::schemas()
        .keys()
        .filter(|name| !listed.contains(*name))
        .collect();
    assert!(missing.is_empty(), "not checked: {missing:?}");

    let mut refuses_new_fields = Vec::new();
    let mut open_arguments = Vec::new();
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        closed(name, &tool["outputSchema"], &mut refuses_new_fields);
        open(name, &tool["inputSchema"], &mut open_arguments);
    }
    f.stop().await;
    assert!(refuses_new_fields.is_empty(), "{refuses_new_fields:#?}");
    assert!(open_arguments.is_empty(), "{open_arguments:#?}");
}
