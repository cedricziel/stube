//! The core's own MCP tools: session and household identity, object resolution and search.

use stube_sdk::mcp::{OutputTrust, ToolAnnotations, ToolSpec};
use stube_sdk::{FieldError, Problem};

/// Reads the last recorded backup attempt for an instance administrator.
pub const BACKUP_STATUS: &str = "backup_status";

/// The tool that reports the caller's session.
pub const WHOAMI: &str = "whoami";

/// The tool that changes the language the caller reads Stube in.
pub const SET_LANGUAGE: &str = "set_language";

/// The tool that lists the caller's households.
pub const LIST_HOUSEHOLDS: &str = "list_households";

/// Lists the current household's members and their household roles.
pub const LIST_HOUSEHOLD_MEMBERS: &str = "list_household_members";

/// The tool that resolves global IDs into summaries.
pub const RESOLVE: &str = "resolve";

/// Searches objects visible to the caller.
pub const SEARCH: &str = "search";

/// Reads the caller's `ActivityStreams` household feed.
pub const ACTIVITY: &str = "activity";

/// Lists the caller's notifications.
pub const LIST_NOTIFICATIONS: &str = "list_notifications";

/// Lists direct shares of one object.
pub const LIST_SHARES: &str = "list_shares";

/// Lists the caller's live links without bearer credentials.
pub const LIST_MY_LINKS: &str = "list_my_links";

/// Creates one direct grant.
pub const SHARE: &str = "share";

pub(crate) const SHARE_NAME: &str = "core_share";

/// Changes the role of one direct grant.
pub const UPDATE_SHARE: &str = "update_share";

pub(crate) const UPDATE_SHARE_NAME: &str = "core_update_share";

/// Withdraws one direct grant.
pub const UNSHARE: &str = "unshare";

pub(crate) const UNSHARE_NAME: &str = "core_unshare";

pub(crate) fn always_confirm(name: &str) -> bool {
    matches!(
        name,
        REVOKE_LINK_NAME | SHARE_NAME | UPDATE_SHARE_NAME | UNSHARE_NAME
    )
}

/// Stops access through an existing link without handling its bearer.
pub const REVOKE_SHARE_LINK: &str = "revoke_share_link";

/// Full name used by the consent page and the confirmation gate.
pub(crate) const REVOKE_LINK_NAME: &str = "core_revoke_share_link";

/// Reads how a module is set for the household and the caller.
pub const GET_SETTINGS: &str = "get_settings";

/// Changes how a module is set for the household or the caller.
pub const UPDATE_SETTINGS: &str = "update_settings";

/// The most IDs [`RESOLVE`] accepts.
pub const MAX_RESOLVE_IDS: usize = 100;

/// The `GET /me/households` object.
fn households_output() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string"},
                        "name": {"type": "string"},
                        "role": {"type": "string"},
                        "current": {"type": "boolean"},
                        "restores": {
                            "type": ["array", "null"],
                            "items": {
                                "type": "object",
                                "properties": {
                                    "id": {"type": "string"},
                                    "backup_taken_at": {"type": "string"},
                                },
                                "required": ["id", "backup_taken_at"],
                                "additionalProperties": false,
                            },
                        },
                    },
                    "required": ["id", "name", "role", "current"],
                    "additionalProperties": false,
                },
            },
            "next_cursor": {"type": ["string", "null"]},
        },
        "required": ["items", "next_cursor"],
        "additionalProperties": false,
    })
}

/// An empty object, the input of the tools that take no arguments.
fn no_arguments() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false,
    })
}

/// The core's tools, for the `core` module to contribute.
///
/// # Errors
///
/// [`IncompleteTool`](stube_sdk::mcp::IncompleteTool) if a builder misses a schema; the
/// core tools all declare theirs.
pub fn tools() -> Result<Vec<ToolSpec>, stube_sdk::mcp::IncompleteTool> {
    let annotations = ToolAnnotations::new(true, false, true, false);
    Ok(vec![
        ToolSpec::builder(
            WHOAMI,
            "Who am I",
            "Reports the signed-in account, household, role, client, scopes and chosen language.",
        )
        .title_in("de", "Angemeldetes Konto anzeigen")
        .input_schema(no_arguments())
        .output_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "account_id": {"type": ["string", "null"]},
                "household_id": {"type": ["string", "null"]},
                "role": {"type": ["string", "null"]},
                "client_id": {"type": ["string", "null"]},
                "scopes": {"type": "array", "items": {"type": "string"}},
                "kind": {"type": "string"},
                "language": {"type": ["string", "null"]},
            },
            "required": [
                "account_id", "household_id", "role", "client_id", "scopes", "kind", "language"
            ],
            "additionalProperties": false,
        }))
        .annotations(annotations)
        .output_trust(OutputTrust::Trusted)
        .rest_counterpart("GET", "/me/session")
        .build()?,
        ToolSpec::builder(
            LIST_HOUSEHOLDS,
            "List households",
            "Lists the households the account belongs to and marks the current one.",
        )
        .title_in("de", "Haushalte auflisten")
        .input_schema(no_arguments())
        .output_schema(households_output())
        .annotations(annotations)
        // Household names are written by owners and admins, so they are user content.
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/me/households")
        .build()?,
        ToolSpec::builder(
            RESOLVE,
            "Resolve objects",
            "Resolves global IDs into the summaries the client renders.",
        )
        .title_in("de", "Objekte nachschlagen")
        .input_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "minItems": 1,
                    "maxItems": MAX_RESOLVE_IDS,
                },
            },
            "required": ["ids"],
            "additionalProperties": false,
        }))
        .output_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "items": {"type": "array", "items": {"type": "object"}},
                "not_found": {"type": "array", "items": {"type": "string"}},
            },
            "required": ["items", "not_found"],
            "additionalProperties": false,
        }))
        .annotations(annotations)
        // Summaries can carry titles from user content.
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST", "/objects/resolve")
        .build()?,
        language_tool()?,
        members_tool(annotations)?,
        backup_tool(annotations)?,
        shares_tool(annotations)?,
        share_tool()?,
        update_share_tool()?,
        unshare_tool()?,
        links_tool(annotations)?,
        revoke_link_tool()?,
        search_tool(annotations)?,
        activity_tool(annotations)?,
        notifications_tool(annotations)?,
        get_settings_tool(annotations)?,
        update_settings_tool()?,
    ])
}

/// The `GET /settings/{module}` object; each module decides which keys it has.
fn settings_output() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "household": {"type": "object", "description": "For everyone in the household"},
            "account": {"type": "object", "description": "Only for you"}
        },
        "required": ["household", "account"],
        "additionalProperties": false
    })
}

fn get_settings_tool(
    annotations: ToolAnnotations,
) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        GET_SETTINGS,
        "Show an app's settings",
        "Lists every setting of one app in this household, such as photos, with its value: household applies to everyone, account only to you. Needs read access to that app.",
    )
    .title_in("de", "Einstellungen einer App anzeigen")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "module": {"type": "string", "description": "The app, such as photos or files"}
        },
        "required": ["module"],
        "additionalProperties": false
    }))
    .output_schema(settings_output())
    .annotations(annotations)
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/settings/{module}")
    .build()
}

fn update_settings_tool() -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        UPDATE_SETTINGS,
        "Change an app's settings",
        "Changes settings of one app. Read them with core_get_settings first and send only the ones to change, few enough for one question; null sets one back to its default. A change can delete data for good, such as a shorter time in the trash. Only a household admin changes settings for the household. Needs write access to that app, and the person confirms every change.",
    )
    .title_in("de", "Einstellungen einer App ändern")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "module": {"type": "string", "description": "The app, such as photos or files"},
            "applies_to": {
                "type": "string",
                "enum": ["household", "account"],
                "description": "household: for everyone. account: only for you"
            },
            "changes": {
                "type": "object",
                "minProperties": 1,
                "description": "New values by setting, such as {\"face_recognition\": true}"
            }
        },
        "required": ["module", "applies_to", "changes"],
        "additionalProperties": false
    }))
    .output_schema(settings_output())
    .annotations(ToolAnnotations::new(false, true, true, false))
    .always_confirm()
    .transactional_replay()
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("PATCH", "/settings/{module}/household")
    .build()
}

fn language_tool() -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    // A string rather than an enum: the server names the languages it has when it refuses one.
    let schema = serde_json::json!({
        "type": "object",
        "properties": {"language": {"type": ["string", "null"]}},
        "required": ["language"],
        "additionalProperties": false,
    });
    ToolSpec::builder(
        SET_LANGUAGE,
        "Change my language",
        "Changes the language you read Stube in, on all your devices: en, de (German with \"du\"), de-x-formal (German with \"Sie\"), or null to follow each device.",
    ).title_in("de", "Meine Sprache ändern")
    .input_schema(schema.clone())
    .output_schema(schema)
    .annotations(ToolAnnotations::new(false, false, true, false))
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("PATCH", "/me")
    .build()
}

fn members_tool(annotations: ToolAnnotations) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        LIST_HOUSEHOLD_MEMBERS,
        "List household members (includes email addresses if you manage members)",
        "Lists members and roles in the current household. Only membership managers see email addresses.",
    ).title_in("de", "Mitglieder des Haushalts auflisten; wer Mitglieder verwaltet, sieht auch E-Mail-Adressen")
    .input_schema(no_arguments())
    .output_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string"},
                        "kind": {"type": "string"},
                        "username": {"type": "string"},
                        "display_name": {"type": "string"},
                        "role": {"type": "string"},
                        "email": {"type": ["string", "null"]}
                    },
                    "required": ["id", "kind", "username", "display_name", "role", "email"],
                    "additionalProperties": false
                }
            },
            "next_cursor": {"type": "null"}
        },
        "required": ["items", "next_cursor"],
        "additionalProperties": false
    }))
    .annotations(annotations)
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/household/members")
    .build()
}

fn notifications_tool(
    annotations: ToolAnnotations,
) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        LIST_NOTIFICATIONS,
        "Notifications",
        "Lists your own notifications in this household, newest first, with the unread count.",
    )
    .title_in("de", "Mitteilungen anzeigen")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "unread": {"type": "boolean", "description": "Only unread notifications"},
            "category": {"type": "string", "description": "Only one category"},
            "limit": {
                "type": "integer",
                "minimum": 0,
                "description": "Items per page; values outside 1 to 100 are clamped, as in REST"
            },
            "cursor": {"type": "string"}
        },
        "additionalProperties": false
    }))
    .output_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "items": {"type": "array", "items": {"type": "object"}},
            "next_cursor": {"type": "string"},
            "unread_count": {"type": "integer"}
        },
        "required": ["items", "unread_count"],
        "additionalProperties": false
    }))
    .annotations(annotations)
    .extra_scopes(["core:read"])
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/notifications")
    .build()
}

fn activity_tool(annotations: ToolAnnotations) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        ACTIVITY,
        "Activity feed",
        "Reads recent visible household activity as an ActivityStreams collection page.",
    ).title_in("de", "Letzte Aktivitäten anzeigen")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "object": {"type": "string", "description": "Filter to a visible global object ID"},
            "limit": {
                "type": "integer",
                "minimum": 0,
                "description": "Maximum activities in this page; values outside 1 to 100 are clamped, as in REST"
            },
            "cursor": {"type": "string"}
        },
        "additionalProperties": false
    }))
    .output_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "@context": {"type": "array"},
            "type": {"type": "string", "const": "OrderedCollectionPage"},
            "id": {"type": "string"},
            "partOf": {"type": "string"},
            "orderedItems": {"type": "array", "items": {"type": "object"}},
            "next": {"type": ["string", "null"]},
            "next_cursor": {"type": ["string", "null"]}
        },
        "required": ["@context", "type", "id", "partOf", "orderedItems", "next_cursor"],
        "additionalProperties": false
    }))
    .annotations(annotations)
    .extra_scopes(["core:read"])
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/activity")
    .build()
}

fn search_tool(annotations: ToolAnnotations) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        SEARCH,
        "Search",
        "Searches visible objects by text, type, facets and update time.",
    )
    .title_in("de", "Suchen")
    .input_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "type": {"type": "array", "items": {"type": "string"}},
                "facet_filters": {
                    "type": "object",
                    "additionalProperties": {
                        "type": "array",
                        "items": {"type": "string"}
                    }
                },
                "facets": {"type": "array", "items": {"type": "string"}},
                "mode": {"type": "string", "enum": ["lexical", "semantic", "hybrid"]},
                "space": {"type": "string"},
                "updated_after": {"type": "string", "format": "date-time"},
                "updated_before": {"type": "string", "format": "date-time"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                "cursor": {"type": "string"}
            },
            "additionalProperties": false
    }))
    .output_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "items": {"type": "array", "items": {"type": "object"}},
                "next_cursor": {"type": ["string", "null"]},
                "facets": {"type": "array", "items": {"type": "object"}},
                "facets_exact": {"type": "boolean"},
                "semantic": {"type": "boolean"}
            },
            "required": ["items", "next_cursor", "facets", "facets_exact", "semantic"],
            "additionalProperties": false
    }))
    .annotations(annotations)
    .extra_scopes(["core:read"])
    // Search results include household-authored titles and snippets.
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/search")
    .build()
}

const SHARED_OBJECT: &str = "^stube:(files:(file|folder)|(calendar|contacts|tasks):added):[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";

fn shares_tool(annotations: ToolAnnotations) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(LIST_SHARES, "List direct shares",
        "List grants on one file, folder, added calendar, added address book or added task list. Requires read access to Files, Calendar, Contacts or Tasks, whichever holds it, and permission to share. Parent grants and public links are excluded. Follow next_cursor until null.").title_in("de", "Direkte Freigaben auflisten")
        .input_schema(serde_json::json!({
            "type":"object","properties":{"object":{"type":"string","pattern":SHARED_OBJECT},"cursor":{"type":"string"}},
            "required":["object"],"additionalProperties":false
        }))
        .output_schema(serde_json::json!({
            "type":"object","properties":{"items":{"type":"array","items":{"type":"object"}},"next_cursor":{"type":["string","null"]}},
            "required":["items","next_cursor"],"additionalProperties":false
        }))
        .annotations(annotations)
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/shares")
        .build()
}

const SUBJECT: &str = "^stube:core:(account|household):[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";

fn share_tool() -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(SHARE, "Share a file, folder, calendar, address book or task list",
        "Give one household account permanent viewer or editor access. Use the account ID from core_list_household_members. An added calendar, address book or task list can also go to all members except guests: use the household's ID as subject with audience members. Requires write access to Files, Calendar, Contacts or Tasks, whichever holds it, and confirmation. Existing direct grants return conflict. Retry with the same key for the original result.").title_in("de", "Datei, Ordner, Kalender, Adressbuch oder Aufgabenliste teilen")
        .input_schema(serde_json::json!({
            "type":"object","properties":{
                "object":{"type":"string","pattern":SHARED_OBJECT},
                "subject":{"type":"string","pattern":SUBJECT},
                "audience":{"type":"string","enum":["members"],"description":"Only and always with the household as subject"},
                "role":{"type":"string","enum":["viewer","editor"]}
            },
            "required":["object","subject","role"],"additionalProperties":false
        }))
        .output_schema(share_output())
        .transactional_replay()
        .annotations(ToolAnnotations::new(false,true,true,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST","/shares")
        .build()
}

/// Refuses a subject that the object of a share tool cannot have, before anyone is asked. A
/// JSON Schema that says so needs a top-level condition, which some apps do not accept.
pub(crate) fn refuse_subject(tool: &str, args: &serde_json::Value) -> Option<Problem> {
    if !matches!(tool, SHARE_NAME | UPDATE_SHARE_NAME | UNSHARE_NAME) {
        return None;
    }
    let starts = |field: &str, with: &str| {
        args[field]
            .as_str()
            .is_some_and(|value| value.starts_with(with))
    };
    let household = starts("subject", "stube:core:household:");
    let (field, message) = if household && starts("object", "stube:files:") {
        (
            "/subject",
            "a file or folder can be shared with accounts only",
        )
    } else if household != args["audience"].is_string() {
        (
            "/audience",
            "a household needs the audience `members`, and an account none",
        )
    } else {
        return None;
    };
    Some(Problem::validation([FieldError::new(field, message)]))
}

fn share_output() -> serde_json::Value {
    serde_json::json!({
        "type":"object","properties":{"id":{"type":"string"},"object":{"type":"object"},
            "subject":{"type":"string"},"audience":{"type":"string"},"role":{"type":"string"},"etag":{"type":"string"},
            "expires_at":{"type":"string"},"created_at":{"type":"string"},"created_by":{"type":"string"}},
        "required":["id","object","subject","role","etag"]
    })
}

fn direct_grant_input() -> serde_json::Value {
    serde_json::json!({
        "type":"object","properties":{
            "object":{"type":"string","pattern":SHARED_OBJECT},
            "id":{"type":"string","pattern":"^stube:core:share:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"},
            "subject":{"type":"string","pattern":SUBJECT},
            "audience":{"type":"string","enum":["members"],"description":"Only and always with the household as subject"},
            "role":{"type":"string","enum":["viewer","editor"]},
            "etag":{"type":"string","pattern":r#"^"[0-9a-f]{32}"$"#}
        },
        "required":["id","object","subject","role","etag"],"additionalProperties":false
    })
}

fn update_share_tool() -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    let mut input = direct_grant_input();
    input["properties"]["new_role"] = input["properties"]["role"].clone();
    input["required"] = serde_json::json!(["id", "object", "subject", "role", "etag", "new_role"]);
    ToolSpec::builder(UPDATE_SHARE, "Change direct access",
        "Copy id, object.id as object, subject, audience if present, role and etag from core_list_shares for one grant. Set new_role to viewer or editor. Requires write access to Files, Calendar, Contacts or Tasks, whichever holds it, and confirmation. Expiry stays unchanged. Retry with the same key for the original result.").title_in("de", "Direkten Zugriff ändern")
        .input_schema(input)
        .output_schema(share_output())
        .transactional_replay()
        .annotations(ToolAnnotations::new(false,true,true,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("PATCH","/shares/{id}")
        .build()
}

fn unshare_tool() -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(UNSHARE, "Remove direct access",
        "Remove one direct grant from core_list_shares. Copy id, object.id as object, subject, audience if present, role and etag. Requires write access to Files, Calendar, Contacts or Tasks, whichever holds it. Other grants can still give access. For an account, results describe its permissions at removal, including on retry.").title_in("de", "Direkten Zugriff entfernen")
        .input_schema(direct_grant_input())
        .output_schema(serde_json::json!({
            "type":"object","properties":{"revoked":{"type":"boolean","const":true},
                "can_view_at_revocation":{"type":"boolean"},"can_edit_at_revocation":{"type":"boolean"}},
            "required":["revoked"],"additionalProperties":false
        }))
        .transactional_replay()
        .annotations(ToolAnnotations::new(false,true,true,false))
        .output_trust(OutputTrust::Trusted)
        .rest_counterpart("DELETE","/shares/{id}")
        .build()
}

fn links_tool(annotations: ToolAnnotations) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(LIST_MY_LINKS, "My active links", "Lists links you created without revealing link secrets.").title_in("de", "Aktive Links anzeigen")
        .input_schema(serde_json::json!({
            "type":"object", "properties":{"cursor":{"type":"string"}}, "additionalProperties": false
        }))
        .output_schema(serde_json::json!({
            "type":"object", "properties":{"items":{"type":"array","items":{"type":"object"}},"next_cursor":{"type":["string","null"]}},
            "required":["items","next_cursor"], "additionalProperties":false
        }))
        .annotations(annotations)
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/share-links")
        .build()
}

fn revoke_link_tool() -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        REVOKE_SHARE_LINK,
        "Revoke share link",
        "Stop guest access through one link. Use its ID from core_list_my_links, never a URL. Requires write access to the linked module.",
    ).title_in("de", "Freigabelink widerrufen")
    .input_schema(serde_json::json!({
        "type":"object",
        "properties":{"id":{"type":"string","pattern":"^stube:core:link:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"}},
        "required":["id"], "additionalProperties":false
    }))
    .output_schema(serde_json::json!({
        "type":"object","properties":{"revoked":{"type":"boolean","const":true}},
        "required":["revoked"],"additionalProperties":false
    }))
    .transactional_replay()
    .annotations(ToolAnnotations::new(false, true, true, false))
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("DELETE", "/share-links/{id}")
    .build()
}

fn backup_tool(annotations: ToolAnnotations) -> Result<ToolSpec, stube_sdk::mcp::IncompleteTool> {
    ToolSpec::builder(
        BACKUP_STATUS,
        "Backup status",
        "Reports the last backup attempt and success, and whether the last update that changed the schema had a copy made first, for instance admins in Stube clients. A recorded success cannot confirm a copy still exists.",
    ).title_in("de", "Stand der Backups anzeigen")
    .input_schema(no_arguments())
    .output_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "backup": {
                "type": ["object", "null"],
                "properties": {
                    "last_attempt_at": {"type": "string", "format": "date-time"},
                    "last_success_at": {"type": ["string", "null"], "format": "date-time"},
                    "last_outcome": {"enum": ["ok", "failed", "full"]}
                },
                "required": ["last_attempt_at", "last_success_at", "last_outcome"],
                "additionalProperties": false
            },
            "alert": {"enum": ["full", "failing", "stopped", null]},
            "last_update": {
                "type": ["object", "null"],
                "properties": {
                    "at": {"type": "string", "format": "date-time"},
                    "outcome": {"enum": ["copied", "no_destination", "without_copy", "no_step"]},
                    "reason": {"type": ["string", "null"]}
                },
                "required": ["at", "outcome", "reason"],
                "additionalProperties": false
            }
        },
        "required": ["backup", "alert", "last_update"],
        "additionalProperties": false
    }))
    .annotations(annotations)
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("GET", "/system/backup")
    .build()
}
