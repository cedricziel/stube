//! The shapes of the caller's own account, sign-ins and credentials, and of the
//! household and its invitations.

use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{AdditionalProperties, ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{RefOr, Required};

use super::{array_of, body, flag, inline, json, nullable_text, object, text, texts};

/// Adds the documented bodies and responses of the routes of this part.
pub(super) fn describe(operation: OperationBuilder, method: &str, path: &str) -> OperationBuilder {
    match (method, path) {
        ("GET", "/me") => operation.response("200", versioned("The caller's account", "Me")),
        ("PATCH", "/me") => operation
            .parameter(if_match("The account's `ETag` as the caller last read it"))
            .request_body(Some(body("MeChange")))
            .response("200", versioned("The changed account", "Me")),
        ("DELETE", "/me") => operation.response("204", Response::new("The account is gone")),
        ("GET", "/me/export") => operation.response(
            "200",
            json("What Stube holds about the account", "MyExport"),
        ),
        ("GET", "/me/session") => operation.response(
            "200",
            json("What the caller's token stands for", "MySession"),
        ),
        ("GET", "/me/sessions") => {
            operation.response("200", json("The caller's sign-ins", "MySignIns"))
        }
        ("DELETE", "/me/sessions/{id}") => {
            operation.response("204", Response::new("The sign-in has ended"))
        }
        ("GET", "/me/passkeys") => {
            operation.response("200", json("The caller's passkeys", "MyPasskeys"))
        }
        ("POST", "/me/passkeys/registration") => operation.response(
            "200",
            json(
                "What the browser needs to make a passkey",
                "PasskeyRegistration",
            ),
        ),
        ("POST", "/me/passkeys/registration/finish") => operation
            .request_body(Some(body("PasskeyRegistrationFinish")))
            .response("201", json("The added passkey", "AddedPasskey")),
        ("DELETE", "/me/passkeys/{id}") => {
            operation.response("204", Response::new("The passkey is gone"))
        }
        ("GET", "/me/federated-identities") => operation.response(
            "200",
            json("The sign-ins with other providers", "LinkedIdentities"),
        ),
        ("DELETE", "/me/federated-identities/{id}") => {
            operation.response("204", Response::new("The provider is no longer linked"))
        }
        ("PUT", "/me/password") => operation
            .request_body(Some(body("PasswordChange")))
            .response("204", Response::new("The password is set")),
        ("POST", "/me/recovery-codes") => operation.response(
            "201",
            json("The new codes, sent only this once", "RecoveryCodes"),
        ),
        ("POST", "/me/watch-sign-ins") => operation.response(
            "201",
            json("The code, sent only this once", "CreatedWatchSignIn"),
        ),
        ("POST", "/me/files-provider-sign-ins") => operation.response(
            "201",
            json(
                "The code, sent only this once",
                "CreatedFilesProviderSignIn",
            ),
        ),
        _ => household(credentials(operation, method, path), method, path),
    }
}

/// The caller's personal access tokens and app passwords.
fn credentials(operation: OperationBuilder, method: &str, path: &str) -> OperationBuilder {
    match (method, path) {
        ("GET", "/me/tokens") => operation.response(
            "200",
            json(
                "The caller's tokens, without values",
                "PersonalAccessTokens",
            ),
        ),
        ("POST", "/me/tokens") => operation
            .request_body(Some(body("PersonalAccessTokenRequest")))
            .response(
                "201",
                json(
                    "The token, sent only this once",
                    "CreatedPersonalAccessToken",
                ),
            ),
        ("DELETE", "/me/tokens/{id}") => {
            operation.response("204", Response::new("The token no longer works"))
        }
        ("GET", "/me/app-passwords") => operation.response(
            "200",
            json("The caller's app passwords, without values", "AppPasswords"),
        ),
        ("POST", "/me/app-passwords") => operation
            .request_body(Some(body("AppPasswordRequest")))
            .response(
                "201",
                json("The password, sent only this once", "CreatedAppPassword"),
            ),
        ("DELETE", "/me/app-passwords/{id}") => {
            operation.response("204", Response::new("The app password no longer works"))
        }
        _ => operation,
    }
}

/// The household, its members' roles and its invitations.
fn household(operation: OperationBuilder, method: &str, path: &str) -> OperationBuilder {
    match (method, path) {
        ("POST", "/households") => operation
            .request_body(Some(body("HouseholdName")))
            .response("201", versioned("The new household", "Household")),
        ("GET", "/household") => {
            operation.response("200", versioned("The caller's household", "Household"))
        }
        ("PATCH", "/household") => operation
            .parameter(if_match(
                "The household's `ETag` as the caller last read it; `*` is refused",
            ))
            .request_body(Some(body("HouseholdName")))
            .response("200", versioned("The renamed household", "Household")),
        ("DELETE", "/household") => {
            operation.response("204", Response::new("The household is gone"))
        }
        ("PATCH", "/household/members/{id}") => operation
            .request_body(Some(body("HouseholdRoleChange")))
            .response("200", json("The changed member", "HouseholdMember")),
        ("DELETE", "/household/members/{id}") => {
            operation.response("204", Response::new("The member has left"))
        }
        ("GET", "/household/invitations") => operation.response(
            "200",
            json("The pending invitations, without links", "Invitations"),
        ),
        ("POST", "/household/invitations") => operation
            .request_body(Some(body("InvitationRequest")))
            .response(
                "201",
                json(
                    "The invitation and its link, sent only this once",
                    "CreatedInvitation",
                ),
            ),
        ("DELETE", "/household/invitations/{id}") => {
            operation.response("204", Response::new("The link no longer works"))
        }
        ("POST", "/invitations/accept") => operation
            .request_body(Some(body("InvitationAcceptance")))
            .response("200", json("The joined household", "AcceptedInvitation")),
        _ => operation,
    }
}

/// The component schemas of the routes of this part.
pub(super) fn components() -> Vec<(&'static str, Schema)> {
    vec![
        ("Me", me()),
        ("MeChange", me_change()),
        ("MySession", my_session()),
        ("MyExport", my_export()),
        ("MySignIn", my_sign_in()),
        ("MySignIns", page_of("MySignIn")),
        ("MyPasskey", my_passkey()),
        (
            "MyPasskeys",
            object(&[("items", array_of("MyPasskey"))], &["items"]),
        ),
        (
            "PasskeyRegistration",
            all(&[("ceremony", text()), ("options", open_object())]),
        ),
        (
            "PasskeyRegistrationFinish",
            all(&[
                ("ceremony", text()),
                ("name", text()),
                ("credential", open_object()),
            ]),
        ),
        ("AddedPasskey", all(&[("id", text()), ("name", text())])),
        ("LinkedIdentity", linked_identity()),
        (
            "LinkedIdentities",
            object(&[("items", array_of("LinkedIdentity"))], &["items"]),
        ),
        (
            "PasswordChange",
            all(&[
                ("password", text()),
                ("totp_secret", text()),
                ("totp_code", text()),
            ]),
        ),
        ("RecoveryCodes", all(&[("codes", texts())])),
        ("PersonalAccessToken", personal_access_token()),
        ("PersonalAccessTokens", page_of("PersonalAccessToken")),
        (
            "PersonalAccessTokenRequest",
            object(
                &[
                    ("name", inline(text())),
                    ("scopes", inline(texts())),
                    ("expires_in_days", inline(integer())),
                ],
                &["name"],
            ),
        ),
        ("CreatedPersonalAccessToken", created_token()),
        ("AppPassword", all(&app_password())),
        ("AppPasswords", page_of("AppPassword")),
        (
            "AppPasswordRequest",
            object(
                &[("name", inline(text())), ("scopes", inline(texts()))],
                &["name"],
            ),
        ),
        ("CreatedAppPassword", {
            let mut members = app_password().to_vec();
            members.push(("password", text()));
            all(&members)
        }),
        (
            "Household",
            all(&[("id", text()), ("name", text()), ("created_at", text())]),
        ),
        ("HouseholdName", all(&[("name", text())])),
        ("HouseholdRoleChange", all(&[("role", text())])),
        ("Invitation", all(&invitation())),
        ("Invitations", page_of("Invitation")),
        (
            "InvitationRequest",
            object(
                &[
                    ("role", inline(text())),
                    ("expires_in_days", inline(integer())),
                    ("max_uses", inline(integer())),
                ],
                &["role"],
            ),
        ),
        ("CreatedInvitation", {
            let mut members = invitation().to_vec();
            members.push(("url", text()));
            all(&members)
        }),
        ("InvitationAcceptance", all(&[("token", text())])),
        (
            "AcceptedInvitation",
            all(&[("household_id", text()), ("role", text())]),
        ),
    ]
}

/// An object whose members are always there.
fn all(members: &[(&str, Schema)]) -> Schema {
    let names: Vec<&str> = members.iter().map(|(name, _)| *name).collect();
    object(&inlined(members), &names)
}

/// An object whose members may each be left out.
fn optional(members: &[(&str, Schema)]) -> Schema {
    object(&inlined(members), &[])
}

fn inlined<'a>(members: &[(&'a str, Schema)]) -> Vec<(&'a str, RefOr<Schema>)> {
    members
        .iter()
        .map(|(name, schema)| (*name, inline(schema.clone())))
        .collect()
}

/// A list of the component `name`. None of these lists is paged: `next_cursor` is
/// always null.
fn page_of(name: &str) -> Schema {
    object(
        &[
            ("items", array_of(name)),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items", "next_cursor"],
    )
}

pub(super) fn integer() -> Schema {
    Schema::Object(ObjectBuilder::new().schema_type(Type::Integer).build())
}

/// An object whose members the document leaves to another standard or to the reader.
fn open_object() -> Schema {
    Schema::Object(
        ObjectBuilder::new()
            .schema_type(Type::Object)
            .additional_properties(Some(AdditionalProperties::FreeForm(true)))
            .build(),
    )
}

/// The caller's account.
fn me() -> Schema {
    let members = [
        ("id", text()),
        ("username", text()),
        ("language", language()),
        ("display_name", text()),
        ("email", nullable_text()),
        ("email_verified", flag()),
        ("instance_admin", flag()),
        ("password_sign_in", flag()),
    ];
    // An app keeps reading servers from before `password_sign_in`.
    let required: Vec<&str> = members
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| *name != "password_sign_in")
        .collect();
    object(&inlined(&members), &required)
}

fn me_change() -> Schema {
    optional(&[
        ("display_name", text()),
        ("username", text()),
        ("language", language()),
    ])
}

/// The caller's token: a link visitor has no account, and an instance admin's token no
/// household and no role.
fn my_session() -> Schema {
    all(&[
        ("account_id", nullable_text()),
        ("household_id", nullable_text()),
        ("role", nullable_text()),
        ("client_id", nullable_text()),
        ("scopes", texts()),
        ("kind", text()),
        ("language", language()),
    ])
}

/// The export: a document to keep, not one for a client to show.
fn my_export() -> Schema {
    let lists = [
        "memberships",
        "consent_grants",
        "sessions",
        "token_grants",
        "personal_access_tokens",
        "passkeys",
        "federated_identities",
    ];
    let mut members = vec![("exported_at", text()), ("account", open_object())];
    members.extend(lists.map(|name| {
        let items = stube_sdk::openapi::openapi::schema::Array::new(open_object());
        (name, Schema::Array(items))
    }));
    all(&members)
}

/// One sign-in: `type` is `browser` or `grant`, and `current` marks this device.
fn my_sign_in() -> Schema {
    all(&[
        ("id", text()),
        ("type", text()),
        ("client", text()),
        ("client_id", nullable_text()),
        ("household", nullable_text()),
        ("household_id", nullable_text()),
        ("created_at", text()),
        ("last_used_at", nullable_text()),
        ("ip", nullable_text()),
        ("current", flag()),
    ])
}

fn my_passkey() -> Schema {
    all(&[
        ("id", text()),
        ("name", text()),
        ("possibly_cloned", flag()),
        ("created_at", text()),
        ("last_used_at", nullable_text()),
    ])
}

fn linked_identity() -> Schema {
    all(&[
        ("id", text()),
        ("provider_name", text()),
        ("iss", text()),
        ("sub", text()),
        ("email", nullable_text()),
        ("linked_at", text()),
    ])
}

fn personal_access_token() -> Schema {
    all(&[
        ("id", text()),
        ("prefix", text()),
        ("name", text()),
        ("household_id", text()),
        ("scopes", texts()),
        ("expires_at", text()),
        ("last_used_at", nullable_text()),
    ])
}

/// A new token with its value.
fn created_token() -> Schema {
    all(&[
        ("id", text()),
        ("token", text()),
        ("prefix", text()),
        ("name", text()),
        ("household_id", text()),
        ("scopes", texts()),
        ("expires_at", text()),
    ])
}

fn app_password() -> [(&'static str, Schema); 7] {
    [
        ("id", text()),
        ("prefix", text()),
        ("name", text()),
        ("household_id", text()),
        ("scopes", texts()),
        ("created_at", text()),
        ("last_used_at", nullable_text()),
    ]
}

fn invitation() -> [(&'static str, Schema); 6] {
    [
        ("id", text()),
        ("role", text()),
        ("expires_at", text()),
        ("max_uses", integer()),
        ("uses", integer()),
        ("created_at", text()),
    ]
}

/// The language Stube speaks to the account's holder.
fn language() -> Schema {
    let mut schema = nullable_text();
    if let Schema::Object(object) = &mut schema {
        object.description =
            Some("A language tag, such as `de`; `null` for each device's own".to_owned());
    }
    schema
}

/// [`json`] with the `ETag` that a later `If-Match` names.
fn versioned(description: &str, name: &str) -> Response {
    let mut tag = Header::new(text());
    tag.description = Some("The version to send as `If-Match` with a change".to_owned());
    let mut response = json(description, name);
    response.headers.insert("ETag".to_owned(), tag.into());
    response
}

/// The required `If-Match` header.
fn if_match(description: &str) -> Parameter {
    let mut parameter = Parameter::new("If-Match");
    parameter.parameter_in = ParameterIn::Header;
    parameter.required = Required::True;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(text().into());
    parameter
}
