//! Each operation contributes both its route and its matching tool.
use axum::{
    http::Method,
    routing::{get, post},
};
use serde_json::json;
use stube_sdk::{
    Contributions, ModuleError, RouteMeta, RouteSpec,
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    route::IdempotencyMode,
};

const ROOT: &str = "/tables";
const TABLE: &str = "/tables/{id}";

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let uuid = json!({"type":"string","format":"uuid"});
    let title = json!({"type":"string"});
    let input = json!({"type":"object","additionalProperties":false,"required":["title"],"properties":{"title":title}});
    let table = json!({"type":"object","required":["id","title","revision","role"],"properties":{
        "id":uuid,"title":title,"revision":{"type":"integer","format":"int64"},
        "role":{"type":"string","enum":["owner","editor","reader"]}}});
    let page = json!({"type":"object","required":["items"],"properties":{"items":{"type":"array","items":table}}});
    let mut list_schema = page.clone();
    list_schema["properties"]["items"]["items"] =
        json!({"$ref":"#/components/schemas/HouseholdTable"});
    let mut definition = table.clone();
    let role = definition["properties"]["role"].take();
    definition["properties"]["role"] = json!({"$ref":"#/components/schemas/TableRole"});
    let components: Components = serde_json::from_value(json!({"schemas":{
        "HouseholdTable":definition,"HouseholdTablePage":list_schema,"TableTitle":input,"TableRole":role
    }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    for (action, operation, description, method, path, handler) in [
        (
            "list",
            "listTables",
            "List visible household tables",
            Method::GET,
            ROOT,
            get(super::list),
        ),
        (
            "get",
            "getTable",
            "Read a table and your access level",
            Method::GET,
            TABLE,
            get(super::get),
        ),
        (
            "create",
            "createTable",
            "Create a private household table",
            Method::POST,
            ROOT,
            post(super::create),
        ),
    ] {
        let listing = action == "list";
        let read = method == Method::GET;
        let output = if listing {
            "HouseholdTablePage"
        } else {
            "HouseholdTable"
        };
        let mut op = json!({"operationId":operation,"tags":["tables"],"responses":{"200":{
            "description":description,"content":{"application/json":{"schema":{"$ref":format!("#/components/schemas/{output}")}}}
        }}});
        if !listing {
            op["responses"]["200"]["headers"] = json!({"ETag":{"schema":{"type":"string"}}});
        }
        let mut args = if read {
            json!({"type":"object","additionalProperties":false,"properties":{}})
        } else {
            input.clone()
        };
        if path == TABLE {
            op["parameters"] = json!([{"name":"id","in":"path","required":true,"schema":uuid}]);
            args["properties"]["id"] = uuid.clone();
            args["required"] = json!(["id"]);
        }
        let mut meta = RouteMeta::rest(&method);
        let mut tool = ToolSpec::builder(action, description, description)
            .rest_counterpart(method.as_str(), path)
            .annotations(ToolAnnotations::new(read, false, read, false))
            .input_schema(args)
            .output_schema(if listing { page.clone() } else { table.clone() })
            .output_trust(OutputTrust::UserControlled);
        if !read {
            op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/TableTitle"}}}});
            meta = meta.with_idempotency(IdempotencyMode::ReplayAuthorized);
            tool = tool.transactional_replay();
        }
        let operation = serde_json::from_value(op).map_err(|e| ModuleError(e.to_string()))?;
        out.add(
            RouteSpec::new(1, method, path, handler, operation)
                .with_meta(meta)
                .with_components(components.clone()),
        );
        out.add(tool.build().map_err(|e| ModuleError(e.to_string()))?);
    }
    Ok(())
}
