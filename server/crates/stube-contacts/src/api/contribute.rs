//! What the module offers for changing contacts: its routes and its tools.
use super::{
    PATH,
    write::{Action, delete_card, patch_card, post_card, put_phone},
};
use crate::{
    books,
    details::{self, inline},
};
use axum::routing::{MethodRouter, delete, patch, post, put};
use http::Method;
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, Deprecation, ModuleCtx, ModuleError, RouteMeta, RouteSpec,
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{Components, RefOr, path::Operation, schema::Schema},
    },
    route::IdempotencyMode,
    time::OffsetDateTime,
};
use stube_vcard::{ContactAddressChange, ContactChange, ContactEntryChange};

/// 28 December 2026, when any number could be changed.
const PHONE_DEPRECATED: i64 = 1_798_416_000;
const PHONE: &str = "/cards/phone";

pub(super) fn action(name: &str) -> Option<Action> {
    Some(match name {
        "create_card" => Action::Create,
        "update_card" => Action::Update,
        "delete_card" => Action::Delete,
        "update_phone" => Action::Phone,
        _ => return None,
    })
}

fn wrong(error: &impl ToString) -> ModuleError {
    ModuleError(error.to_string())
}

fn schemas() -> Result<Vec<(&'static str, RefOr<Schema>)>, ModuleError> {
    let mut create = json!(ContactChange::schema());
    create["description"] = json!(
        "A new contact with at least a name, a company, an email address or a number. No entry has an id."
    );
    create["properties"]["book"] = json!({"type":"string",
        "description":"The global ID of the address book, from contacts_list_books. It says who sees the contact"});
    create["required"] = json!(["book"]);
    create["properties"]["phone"] =
        json!({"type":"string","description":"One number without a label, in place of phones"});
    Ok(vec![
        ("ContactChange", ContactChange::schema()),
        ("ContactEntryChange", ContactEntryChange::schema()),
        ("ContactAddressChange", ContactAddressChange::schema()),
        (
            "ContactCreate",
            serde_json::from_value(create).map_err(|e| wrong(&e))?,
        ),
    ])
}

/// One way to change contacts, for a request and for an assistant.
struct Offer {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    /// Over what is already saved.
    destructive: bool,
    arguments: Value,
    output: Value,
    method: Method,
    path: &'static str,
    handler: MethodRouter<ModuleCtx>,
    operation: Value,
    deprecated: bool,
}

impl Offer {
    fn add(self, out: &mut Contributions, components: Components) -> Result<(), ModuleError> {
        let operation: Operation = serde_json::from_value(self.operation).map_err(|e| wrong(&e))?;
        let mut meta =
            RouteMeta::rest(&self.method).with_idempotency(IdempotencyMode::ReplayAuthorized);
        if self.deprecated {
            let since =
                OffsetDateTime::from_unix_timestamp(PHONE_DEPRECATED).map_err(|e| wrong(&e))?;
            meta = meta.deprecated(Deprecation::new(since, None).map_err(|e| wrong(&e))?);
        }
        out.add(
            ToolSpec::builder(self.name, self.title, self.description)
                .title_in("de", german_title(self.name))
                .input_schema(self.arguments)
                .output_schema(self.output)
                .output_trust(OutputTrust::UserControlled)
                .transactional_replay()
                .annotations(ToolAnnotations::new(false, self.destructive, false, false))
                .rest_counterpart(self.method.as_str(), self.path)
                .build()
                .map_err(|e| wrong(&e))?,
        );
        out.add(
            RouteSpec::new(1, self.method, self.path, self.handler, operation)
                .with_components(components)
                .with_meta(meta),
        );
        Ok(())
    }
}

/// A tool names the contact and the revision that a request has in its path and header.
fn of_one(mut change: Value) -> Value {
    change["properties"]["card"] =
        json!({"type":"string","description":"The contact's href from contacts_list_cards"});
    change["properties"]["revision"] = json!({"type":"string","format":"uuid",
        "description":"The revision from contacts_get_card. Someone else's newer change is never overwritten"});
    change["properties"]["book"] = books::argument();
    change["required"] = json!(["card", "revision"]);
    change
}

fn sends(schema: &Value) -> Value {
    json!({"required":true,"content":{"application/json":{"schema":schema}}})
}

fn answers(status: &str, description: &str, schema: &Value) -> Value {
    json!({(status):{"description":description,"content":{"application/json":{"schema":schema}}}})
}

pub(super) fn contribute(out: &mut Contributions, item: &Value) -> Result<(), ModuleError> {
    let schemas = schemas()?;
    let named = |name: &str| json!({"$ref": format!("#/components/schemas/{name}")});
    let one = json!([details::name(), books::parameter(),
        {"in":"header","required":true,"name":"If-Match","schema":{"type":"string"},
         "description":"The quoted revision that the change is based on"}]);
    let phone = json!({"type":"object","additionalProperties":false,"required":["href","revision","phone"],"properties":{
        "href":{"type":"string"},"revision":{"type":"string","format":"uuid"},"phone":{"type":"string","maxLength":64}}});
    let mut components = Components::new();
    for (name, schema) in &schemas {
        components
            .schemas
            .insert((*name).to_owned(), schema.clone());
    }
    let offers = [
        Offer {
            name: "create_card",
            title: "Create a contact",
            description: "Save a new contact with any fields that contacts_get_card shows. Take the ID of the address book from contacts_list_books, and use the private book unless the person asked to share the contact. Every household member except guests can see and change a contact in the shared book.",
            destructive: false,
            arguments: inline("ContactCreate", &schemas),
            output: item.clone(),
            method: Method::POST,
            path: PATH,
            handler: post(post_card),
            operation: json!({"operationId":"createSharedContact","tags":["contacts"],
                "requestBody":sends(&named("ContactCreate")),
                "responses":answers("201", "The new contact. The quoted ETag is its revision", item)}),
            deprecated: false,
        },
        Offer {
            name: "update_card",
            title: "Change a contact",
            description: "Change any fields of a contact and keep all others, for everyone who sees its address book. Read it with contacts_get_card first: a list replaces the whole list, and entries stay by their id. A photo replaces the one that is there.",
            destructive: true,
            arguments: of_one(inline("ContactChange", &schemas)),
            output: details::card_schema(),
            method: Method::PATCH,
            path: details::PATH,
            handler: patch(patch_card),
            operation: json!({"operationId":"updateContact","tags":["contacts"],"parameters":one,
                "requestBody":sends(&named("ContactChange")),
                "responses":{"200":{
                    "description":"The whole contact after the change",
                    "headers":{"ETag":{"schema":{"type":"string"},"description":"The new revision"}},
                    "content":{"application/json":{"schema":named("ContactCard")}}}}}),
            deprecated: false,
        },
        Offer {
            name: "delete_card",
            title: "Delete a contact",
            description: "Delete a contact for everyone who sees its address book, and on their phones. It stays in Recently deleted for 30 days and contacts_restore_card brings it back. Ask the person first.",
            destructive: true,
            arguments: of_one(
                json!({"type":"object","additionalProperties":false,"properties":{}}),
            ),
            output: json!({"type":"object","required":["deleted"],"properties":{"deleted":{"type":"boolean"}}}),
            method: Method::DELETE,
            path: details::PATH,
            handler: delete(delete_card),
            operation: json!({"operationId":"deleteContact","tags":["contacts"],"parameters":one,
                "description":"Delete a contact for everyone who sees its address book, and on their phones. It can be restored for 30 days",
                "responses":{"204":{"description":"The contact is gone"}}}),
            deprecated: false,
        },
        Offer {
            name: "update_phone",
            title: "Change first shared phone number",
            description: "Deprecated: use contacts_update_card, which changes any number. This one changes only the first, in the shared address book.",
            destructive: true,
            arguments: phone.clone(),
            output: item.clone(),
            method: Method::PUT,
            path: PHONE,
            handler: put(put_phone),
            operation: json!({"operationId":"updateSharedPhone","tags":["contacts"],
                "description":"Changes only the first number, in the shared address book. Use updateContact, which changes any field.",
                "requestBody":sends(&phone),
                "responses":answers("200", "The changed contact", item)}),
            deprecated: true,
        },
    ];
    for offer in offers {
        offer.add(out, components.clone())?;
    }
    Ok(())
}

/// The title on the German consent page; `consent_words` fails for a tool without one.
fn german_title(action: &str) -> &'static str {
    match action {
        "create_card" => "Kontakt anlegen",
        "update_card" => "Kontakt ändern",
        "delete_card" => "Kontakt löschen",
        "update_phone" => "Erste geteilte Telefonnummer ändern",
        _ => "",
    }
}
