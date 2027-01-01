//! Every tool answer a test sees, held to a schema that allows no undeclared field
//! (mcp-host design D3). A tool may leave its output schema open, and connected clients
//! always get an open one, so only this tells us that an answer carries more than it says.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{Value, json};
use stube_sdk::Module;
use stube_sdk::mcp::ToolSpec;

/// The modules a household can use.
pub fn modules() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(stube_calendar::Calendar::default()),
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_files::Files::default()),
        Box::new(stube_music::Music::default()),
        Box::new(stube_photos::Photos::default()),
        Box::new(stube_tasks::Tasks::default()),
        Box::new(stube_workflows::Workflows::default()),
    ]
}

/// The output schema of every tool of the core and of [`modules`], by full name.
pub fn schemas() -> &'static BTreeMap<String, Value> {
    static SCHEMAS: OnceLock<BTreeMap<String, Value>> = OnceLock::new();
    SCHEMAS.get_or_init(|| {
        stube::server::contributions_for(modules())
            .unwrap()
            .get::<ToolSpec>()
            .map(|(module, tool)| {
                let name = format!("{module}_{}", tool.action);
                (name, tool.output_schema.clone())
            })
            .collect()
    })
}

/// Panics when `answer` has a field that `tool` does not declare. Tools of test modules are
/// not looked at.
pub fn assert_declared(tool: &str, answer: &Value) {
    let Some(schema) = schemas().get(tool) else {
        return;
    };
    let mut strict = schema.clone();
    close(&mut strict);
    let undeclared = jsonschema::validate(&strict, answer)
        .err()
        .map(|error| format!("at \"{}\": {error}", error.instance_path()));
    assert_eq!(undeclared, None, "{tool} against its output schema");
}

/// Forbids undeclared fields wherever `schema` names the fields of an object and says
/// nothing about others.
fn close(schema: &mut Value) {
    match schema {
        Value::Object(keywords) => {
            keywords.values_mut().for_each(close);
            let names_fields = keywords.get("properties").is_some_and(Value::is_object)
                && keywords.contains_key("type");
            if names_fields && !keywords.contains_key("unevaluatedProperties") {
                keywords
                    .entry("additionalProperties")
                    .or_insert(json!(false));
            }
        }
        Value::Array(values) => values.iter_mut().for_each(close),
        _ => {}
    }
}
