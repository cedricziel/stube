//! Each operation contributes both its route and its matching tool.
use axum::{
    Extension,
    http::Method,
    routing::{get, patch, post},
};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, ModuleError, RouteMeta, RouteSpec,
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    route::IdempotencyMode,
};

const ROOT: &str = "/tables";
const TABLE: &str = "/tables/{id}";
const FIELDS: &str = "/tables/{id}/fields";
const FIELD: &str = "/tables/{id}/fields/{field}";

fn reference(name: &str) -> Value {
    json!({"$ref":format!("#/components/schemas/{name}")})
}

fn schemas() -> Value {
    let name = json!({"type":"string"});
    let uuid = json!({"type":"string","format":"uuid"});
    let kind = json!({"type":"string","enum":["text","decimal","boolean","date"]});
    let field = json!({"type":"object","required":["id","name","kind"],"properties":{"id":uuid,"name":name,"kind":reference("TableFieldKind")}});
    let table = json!({"type":"object","required":["id","title","revision","role","fields"],"properties":{
        "id":uuid,"title":name,"revision":{"type":"integer","format":"int64"},
        "role":reference("TableRole"),"fields":{"type":"array","items":reference("TableField")}}});
    json!({
        "TableRole":{"type":"string","enum":["owner","editor","reader"]},
        "TableFieldKind":kind,"TableField":field,"HouseholdTable":table,
        "HouseholdTablePage":{"type":"object","required":["items"],"properties":{"items":{"type":"array","items":reference("HouseholdTable")}}},
        "TableTitle":{"type":"object","additionalProperties":false,"required":["title"],"properties":{"title":name}},
        "NewTableField":{"type":"object","additionalProperties":false,"required":["name","kind"],"properties":{"name":name,"kind":reference("TableFieldKind")}},
        "TableFieldName":{"type":"object","additionalProperties":false,"required":["name"],"properties":{"name":name}}
    })
}

// MCP validates each tool schema independently of the OpenAPI components.
fn tool_schema(schema: &Value, definitions: &Value) -> Value {
    if let Some(name) = schema["$ref"]
        .as_str()
        .and_then(|r| r.strip_prefix("#/components/schemas/"))
    {
        return tool_schema(&definitions[name], definitions);
    }
    match schema {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), tool_schema(v, definitions)))
                .collect(),
        ),
        _ => schema.clone(),
    }
}

type Endpoint = (
    &'static str,
    &'static str,
    &'static str,
    Method,
    &'static str,
    axum::routing::MethodRouter<stube_sdk::ModuleCtx>,
    Option<&'static str>,
);

fn endpoints() -> [Endpoint; 6] {
    [
        (
            "list",
            "listTables",
            "List visible household tables",
            Method::GET,
            ROOT,
            get(super::list),
            None,
        ),
        (
            "get",
            "getTable",
            "Read a table and your access level",
            Method::GET,
            TABLE,
            get(super::get),
            None,
        ),
        (
            "create",
            "createTable",
            "Create a private household table",
            Method::POST,
            ROOT,
            post(super::create),
            Some("TableTitle"),
        ),
        (
            "rename",
            "renameTable",
            "Rename a table you own",
            Method::PATCH,
            TABLE,
            patch(super::alter),
            Some("TableTitle"),
        ),
        (
            "add_field",
            "addTableField",
            "Add a typed column to a table you own",
            Method::POST,
            FIELDS,
            post(super::alter),
            Some("NewTableField"),
        ),
        (
            "rename_field",
            "renameTableField",
            "Rename a column without changing its values",
            Method::PATCH,
            FIELD,
            patch(super::alter),
            Some("TableFieldName"),
        ),
    ]
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let definitions = schemas();
    let components: Components = serde_json::from_value(json!({"schemas":definitions}))
        .map_err(|e| ModuleError(e.to_string()))?;
    for (action, operation, description, method, path, handler, body) in endpoints() {
        let listing = action == "list";
        let read = method == Method::GET;
        let output = if listing {
            "HouseholdTablePage"
        } else {
            "HouseholdTable"
        };
        let mut op = json!({"operationId":operation,"tags":["tables"],"responses":{"200":{
            "description":description,"content":{"application/json":{"schema":reference(output)}}
        }}});
        if !listing {
            op["responses"]["200"]["headers"] = json!({"ETag":{"schema":{"type":"string"}}});
        }
        let mut args = body.map_or_else(
            || json!({"type":"object","additionalProperties":false,"properties":{}}),
            |name| tool_schema(&definitions[name], &definitions),
        );
        let mut params = vec![];
        for name in ["id", "field"]
            .into_iter()
            .filter(|n| path.contains(&format!("{{{n}}}")))
        {
            let uuid = json!({"type":"string","format":"uuid"});
            let description = if name == "id" {
                "Table UUID"
            } else {
                "Field UUID"
            };
            params.push(json!({
                "name":name,"in":"path","description":description,"required":true,"schema":uuid
            }));
            args["properties"][name] = uuid;
        }
        if !read && path != ROOT {
            params.push(
                json!({"name":"If-Match","in":"header","required":true,"schema":{"type":"string"}}),
            );
            args["properties"]["revision"] = json!({"type":"integer","format":"int64"});
        }
        op["parameters"] = json!(params);
        if !listing {
            args["required"] = json!(
                args["properties"]
                    .as_object()
                    .into_iter()
                    .flat_map(serde_json::Map::keys)
                    .collect::<Vec<_>>()
            );
        }
        let mut meta = RouteMeta::rest(&method);
        let mut tool = ToolSpec::builder(action, description, description)
            .rest_counterpart(method.as_str(), path)
            .annotations(ToolAnnotations::new(read, false, read, false))
            .input_schema(args)
            .output_schema(tool_schema(&definitions[output], &definitions))
            .output_trust(OutputTrust::UserControlled);
        if let Some(name) = body {
            op["requestBody"] =
                json!({"required":true,"content":{"application/json":{"schema":reference(name)}}});
            meta = meta.with_idempotency(IdempotencyMode::ReplayAuthorized);
            tool = tool.transactional_replay();
        }
        let operation = serde_json::from_value(op).map_err(|e| ModuleError(e.to_string()))?;
        out.add(
            RouteSpec::new(1, method, path, handler.layer(Extension(action)), operation)
                .with_meta(meta)
                .with_components(components.clone()),
        );
        out.add(tool.build().map_err(|e| ModuleError(e.to_string()))?);
    }
    Ok(())
}
