//! Each operation contributes both its route and its matching tool.
use axum::{
    Extension,
    http::Method,
    routing::{delete, get, patch, post, put},
};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, ModuleError, RouteMeta, RouteSpec,
    mcp::{OutputTrust, ResourceSpec, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    route::IdempotencyMode,
};

const ROOT: &str = "/tables";
const TABLE: &str = "/tables/{id}";
const EXPORT: &str = "/tables/{id}/export";
const FIELDS: &str = "/tables/{id}/fields";
const ROWS: &str = "/tables/{id}/rows";
const ROW: &str = "/tables/{id}/rows/{row}";
const FIELD: &str = "/tables/{id}/fields/{field}";
const APPS: &str = "/apps";
const APP: &str = "/apps/{id}";
const MEMBERS: &str = "/tables/{id}/members";
const MEMBER: &str = "/tables/{id}/members/{account}";
const ACCOUNT_DESCRIPTION: &str = "Account global ID in the form `stube:core:account:<UUID>`";
const APP_ID_DESCRIPTION: &str = "The app's local UUID, the last part of its global ID";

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
    let app_id = json!({"type":"string","description":"Global app ID: stube:tables:app:<uuid>"});
    let table_id = json!({"type":"string","format":"uuid","description":"The table's local UUID"});
    let app = json!({"type":"object","required":["id","table_id","name","icon"],"properties":{
        "id":app_id,"table_id":table_id,"name":name,"icon":name}});
    let entry = json!({"type":"object","required":["id","name","icon"],"properties":{
        "id":app_id,"name":name,"icon":name}});
    let variants = ["text", "decimal", "date", "boolean"].map(|kind| {
        let data_type = if kind == "boolean" {
            "boolean"
        } else {
            "string"
        };
        json!({"type":"object","required":["kind","value"],"properties":{
            "kind":{"type":"string","enum":[kind]},"value":{"type":data_type}}})
    });
    let cells = json!({"type":"object","additionalProperties":reference("TableCell")});
    let revision = json!({"type":"integer","format":"int64"});
    let export_link = json!({"type":"object","required":["uri"],"properties":{
        "uri":{"type":"string","description":"Global table resource URI in the form stube:tables:collection:<UUID>"}}});
    json!({
        "TableResourceLink":export_link,
        "TableCell":{"oneOf":variants},
        "TableRow":{"type":"object","required":["id","revision","cells"],"properties":{"id":uuid,"revision":revision,"cells":cells}},
        "DeletedTableRow":{"type":"object","required":["id","revision"],"properties":{"id":uuid,"revision":revision}},
        "NewTableRow":{"type":"object","additionalProperties":false,"required":["cells"],"properties":{"cells":cells}},
        "TablePatch":{"type":"object","additionalProperties":false,"required":["cells"],"properties":{"cells":{"type":"object","additionalProperties":{"oneOf":[{"type":"null"},reference("TableCell")]}}}},
        "TableRowPage":{"type":"object","required":["items","next_cursor"],"properties":{"items":{"type":"array","items":reference("TableRow")},"next_cursor":{"type":["string","null"]}}},
        "TableRole":{"type":"string","enum":["owner","editor","reader"]},
        "TableGrantRole":{"type":"string","enum":["reader","editor"]},
        "TableMember":{"type":"object","required":["account_id","role"],"properties":{
            "account_id":{"type":"string","description":ACCOUNT_DESCRIPTION},
            "role":reference("TableGrantRole")}},
        "TableMemberPage":{"type":"object","required":["items"],"properties":{"items":{"type":"array","items":reference("TableMember")}}},
        "TableGrant":{"type":"object","additionalProperties":false,"required":["role"],"properties":{"role":reference("TableGrantRole")}},
        "TableFieldKind":kind,"TableField":field,"HouseholdTable":table,
        "HouseholdTablePage":{"type":"object","required":["items"],"properties":{"items":{"type":"array","items":reference("HouseholdTable")}}},
        "TableTitle":{"type":"object","additionalProperties":false,"required":["title"],"properties":{"title":name}},
        "NewTableField":{"type":"object","additionalProperties":false,"required":["name","kind"],"properties":{"name":name,"kind":reference("TableFieldKind")}},
        "TableFieldName":{"type":"object","additionalProperties":false,"required":["name"],"properties":{"name":name}},
        "HouseholdApp":app,"HouseholdAppEntry":entry,
        "HouseholdAppListing":{"type":"object","required":["items"],"properties":{"items":{"type":"array","items":reference("HouseholdAppEntry")}}},
        "NewHouseholdApp":{"type":"object","additionalProperties":false,"required":["table_id","name","icon"],"properties":{
            "table_id":table_id,"name":name,"icon":name}}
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
        Value::Array(values) => {
            Value::Array(values.iter().map(|v| tool_schema(v, definitions)).collect())
        }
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

fn row_endpoints() -> [Endpoint; 5] {
    [
        (
            "list_rows",
            "listTableRows",
            "Filter and order table rows",
            Method::GET,
            ROWS,
            get(super::list_rows),
            None,
        ),
        (
            "get_row",
            "getTableRow",
            "Read one table row",
            Method::GET,
            ROW,
            get(super::get_row),
            None,
        ),
        (
            "add_row",
            "addTableRow",
            "Add a table row",
            Method::POST,
            ROWS,
            post(super::alter),
            Some("NewTableRow"),
        ),
        (
            "edit_row",
            "editTableRow",
            "Edit supplied cells or clear them with null",
            Method::PATCH,
            ROW,
            patch(super::alter),
            Some("TablePatch"),
        ),
        (
            "delete_row",
            "deleteTableRow",
            "Delete a table row",
            Method::DELETE,
            ROW,
            delete(super::delete_row),
            None,
        ),
    ]
}

fn member_endpoints() -> [Endpoint; 3] {
    [
        (
            "list_members",
            "listTableMembers",
            "List direct member grants on a table you own",
            Method::GET,
            MEMBERS,
            get(super::list_members),
            None,
        ),
        (
            "share",
            "shareTable",
            "Give a household member reader or editor access",
            Method::PUT,
            MEMBER,
            put(super::share),
            Some("TableGrant"),
        ),
        (
            "revoke",
            "revokeTable",
            "Remove a household member's access to a table",
            Method::DELETE,
            MEMBER,
            delete(super::revoke),
            None,
        ),
    ]
}

fn endpoints() -> [Endpoint; 7] {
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
            "read",
            "readTable",
            "Download a table's schema and rows as a ZIP archive by UUID",
            Method::GET,
            EXPORT,
            get(super::export),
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

fn app_endpoints() -> [Endpoint; 4] {
    [
        (
            "list_apps",
            "listTableApps",
            "List launcher apps you can open",
            Method::GET,
            APPS,
            get(super::list_apps),
            None,
        ),
        (
            "get_app",
            "getTableApp",
            "Read a launcher app and the table it opens",
            Method::GET,
            APP,
            get(super::get_app),
            None,
        ),
        (
            "publish_app",
            "publishTableApp",
            "Publish a table you own as a launcher app",
            Method::POST,
            APPS,
            post(super::publish_app),
            Some("NewHouseholdApp"),
        ),
        (
            "unpublish_app",
            "unpublishTableApp",
            "Remove a launcher app you own",
            Method::DELETE,
            APP,
            delete(super::unpublish_app),
            None,
        ),
    ]
}

fn request_args(
    definitions: &Value,
    action: &str,
    path: &str,
    read: bool,
    body: Option<&str>,
) -> (Value, Vec<Value>) {
    let app = path.starts_with(APPS);
    let mut args = body.map_or_else(
        || json!({"type":"object","additionalProperties":false,"properties":{}}),
        |name| tool_schema(&definitions[name], definitions),
    );
    let mut params = vec![];
    for (name, description) in [
        (
            "id",
            if app {
                APP_ID_DESCRIPTION
            } else {
                "Table UUID"
            },
        ),
        ("field", "Field UUID"),
        ("row", "Row UUID"),
    ] {
        if !path.contains(&format!("{{{name}}}")) {
            continue;
        }
        let uuid = json!({"type":"string","format":"uuid"});
        params.push(json!({
            "name":name,"in":"path","description":description,"required":true,"schema":uuid
        }));
        args["properties"][name] = if app && name == "id" {
            json!({"type":"string","format":"uuid","description":description})
        } else {
            uuid
        };
    }
    if path.contains("{account}") {
        let schema = json!({"type":"string","description":ACCOUNT_DESCRIPTION});
        params.push(json!({
            "name":"account","in":"path","description":ACCOUNT_DESCRIPTION,"required":true,
            "schema":{"type":"string"}
        }));
        args["properties"]["account"] = schema;
    }
    if !read && !app && path != ROOT && path != ROWS {
        params.push(
            json!({"name":"If-Match","in":"header","required":true,"schema":{"type":"string"}}),
        );
        args["properties"]["revision"] = json!({"type":"integer","format":"int64"});
    }
    if !matches!(action, "list" | "list_apps") {
        args["required"] = json!(
            args["properties"]
                .as_object()
                .into_iter()
                .flat_map(serde_json::Map::keys)
                .collect::<Vec<_>>()
        );
    }
    if action == "list_rows" {
        for (name, schema) in [
            ("filter_field", json!({"type":"string","format":"uuid"})),
            ("filter_kind", definitions["TableFieldKind"].clone()),
            ("filter_value", json!({"type":"string"})),
            ("sort_field", json!({"type":"string","format":"uuid"})),
            ("descending", json!({"type":"boolean"})),
            ("limit", json!({"type":"integer","minimum":1,"maximum":100})),
            ("cursor", json!({"type":"string"})),
        ] {
            params.push(json!({"name":name,"in":"query","required":false,"schema":schema}));
            args["properties"][name] = schema;
        }
    }
    (args, params)
}

fn build_endpoint(
    definitions: &Value,
    components: &Components,
    (action, operation, description, method, path, handler, body): Endpoint,
) -> Result<(RouteSpec, ToolSpec), ModuleError> {
    let tagged = !path.starts_with(APPS)
        && !matches!(action, "list" | "list_rows" | "list_members" | "read");
    let read = method == Method::GET;
    let output = match action {
        "list" => "HouseholdTablePage",
        "list_members" => "TableMemberPage",
        "list_apps" => "HouseholdAppListing",
        "list_rows" => "TableRowPage",
        "read" => "TableResourceLink",
        "delete_row" => "DeletedTableRow",
        "get_row" | "add_row" | "edit_row" => "TableRow",
        "get_app" | "publish_app" | "unpublish_app" => "HouseholdApp",
        _ => "HouseholdTable",
    };
    let content = if action == "read" {
        json!({"application/zip":{"schema":{"type":"string","format":"binary"}}})
    } else {
        json!({"application/json":{"schema":reference(output)}})
    };
    let mut op = json!({"operationId":operation,"tags":["tables"],"responses":{"200":{
        "description":description,"content":content
    }}});
    if tagged {
        op["responses"]["200"]["headers"] = json!({"ETag":{"schema":{"type":"string"}}});
    }
    let (args, params) = request_args(definitions, action, path, read, body);
    op["parameters"] = json!(params);
    let mut meta = RouteMeta::rest(&method);
    if action == "read" {
        meta = meta.streaming();
    }
    let mut tool = ToolSpec::builder(action, description, description)
        .title_in("de", german_title(action))
        .rest_counterpart(method.as_str(), path)
        .annotations(ToolAnnotations::new(
            read,
            method == Method::DELETE,
            read,
            false,
        ))
        .input_schema(args)
        .output_schema(tool_schema(&definitions[output], definitions))
        .output_trust(OutputTrust::UserControlled);
    if let Some(name) = body {
        op["requestBody"] =
            json!({"required":true,"content":{"application/json":{"schema":reference(name)}}});
    }
    if !read {
        meta = meta.with_idempotency(IdempotencyMode::ReplayAuthorized);
        tool = tool.transactional_replay();
    }
    let operation =
        serde_json::from_value(op).map_err(|e| ModuleError(format!("{action}: {e}")))?;
    let route = RouteSpec::new(1, method, path, handler.layer(Extension(action)), operation)
        .with_meta(meta)
        .with_components(Components::clone(components));
    let tool = tool.build().map_err(|e| ModuleError(e.to_string()))?;
    Ok((route, tool))
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let definitions = schemas();
    let components: Components = serde_json::from_value(json!({"schemas":definitions}))
        .map_err(|e| ModuleError(e.to_string()))?;
    for spec in endpoints()
        .into_iter()
        .chain(row_endpoints())
        .chain(member_endpoints())
        .chain(app_endpoints())
    {
        let (route, tool) = build_endpoint(&definitions, &components, spec)?;
        out.add(route);
        out.add(tool);
    }
    out.add(ResourceSpec::new("collection", "application/zip", false));
    Ok(())
}

/// The title on the German consent page; `consent_words` fails for a tool without one.
fn german_title(action: &str) -> &'static str {
    match action {
        "list" => "Sichtbare Tabellen des Haushalts auflisten",
        "read" => "Aufbau und Zeilen einer Tabelle als ZIP-Archiv herunterladen",
        "get" => "Tabelle und deine Zugriffsstufe lesen",
        "create" => "Private Tabelle anlegen",
        "rename" => "Eigene Tabelle umbenennen",
        "add_field" => "Spalte mit Typ zu einer eigenen Tabelle hinzufügen",
        "rename_field" => "Spalte umbenennen, ohne ihre Werte zu ändern",
        "list_rows" => "Zeilen einer Tabelle filtern und sortieren",
        "get_row" => "Eine Zeile einer Tabelle lesen",
        "add_row" => "Zeile hinzufügen",
        "edit_row" => "Angegebene Zellen ändern oder mit null leeren",
        "delete_row" => "Zeile löschen",
        "list_members" => "Direkte Freigaben einer eigenen Tabelle auflisten",
        "share" => "Einem Mitglied Lese- oder Schreibzugriff geben",
        "revoke" => "Zugriff eines Mitglieds auf eine Tabelle entfernen",
        "list_apps" => "Apps aus Tabellen auflisten, die du öffnen kannst",
        "get_app" => "Eine App und ihre Tabelle lesen",
        "publish_app" => "Eigene Tabelle als App veröffentlichen",
        "unpublish_app" => "Eigene App entfernen",
        _ => "",
    }
}
