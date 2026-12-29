//! The request and response shapes of identity's household-admin routes and
//! `GET /me/households`, as the `OpenAPI`
//! document (and so every generated client) must see them: without them a generated
//! client types a list or a one-time secret as `void`.

use stube_sdk::openapi::openapi::content::Content;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{
    AdditionalProperties, Array, ArrayBuilder, ObjectBuilder, OneOfBuilder, Schema, SchemaType,
    Type,
};
use stube_sdk::openapi::openapi::{Components, Ref, RefOr, Required};

/// Adds the documented bodies and responses of the routes `documents` lists.
pub(super) fn describe(operation: OperationBuilder, method: &str, path: &str) -> OperationBuilder {
    let operation = match path_id(path) {
        Some(description) => operation.parameter(id_parameter(description)),
        None => operation,
    };
    match (method, path) {
        ("GET", "/me/households") => operation.response(
            "200",
            json("The households the account belongs to", "MyHouseholds"),
        ),
        ("GET", "/household/members") => {
            operation.response("200", json("The household's members", "HouseholdMembers"))
        }
        ("GET", "/household/former-members") => operation.response(
            "200",
            json("Those who left or were removed", "FormerHouseholdMembers"),
        ),
        ("GET", "/household/join-rules") => operation.response(
            "200",
            json("The household's rules and trusted providers", "JoinRules"),
        ),
        ("POST", "/household/join-rules") => operation
            .request_body(Some(body("JoinRuleRequest")))
            .response("201", json("The pending rule", "JoinRule")),
        ("DELETE", "/household/join-rules/{id}") => {
            operation.response("204", Response::new("The rule is gone"))
        }
        ("POST", "/household/service-accounts") => operation
            .request_body(Some(body("ServiceAccountRequest")))
            .response(
                "201",
                json(
                    "The account and its one-time secret",
                    "CreatedServiceAccount",
                ),
            ),
        ("POST", "/household/service-accounts/{id}/secret") => {
            operation.response("200", json("The new secret", "RotatedSecret"))
        }
        ("DELETE", "/household/service-accounts/{id}") => {
            operation.response("204", Response::new("The account is gone"))
        }
        ("GET", "/household/audit/recoveries") => operation.response(
            "200",
            json(
                "The recovery links issued for this household's members",
                "RecoveryAudit",
            ),
        ),
        ("GET", "/me/recovery-codes") => operation.response(
            "200",
            json(
                "Whether a recovery code is left to use",
                "RecoveryCodeStatus",
            ),
        ),
        ("POST", "/me/sign-out") => operation
            .request_body(Some(body("SignOutRequest")))
            .response("204", Response::new("The other sign-ins have ended")),
        ("POST", "/household/members/{id}/sign-out") => operation
            .request_body(Some(body("MemberSignOutRequest")))
            .response("204", Response::new("The member has to sign in again")),
        ("GET", "/identity-providers") => {
            operation.response("200", json("The sign-in providers", "IdentityProviders"))
        }
        ("POST", "/identity-providers") => operation
            .request_body(Some(body("IdentityProviderRequest")))
            .response("201", json("The added provider", "IdentityProvider")),
        ("GET", "/identity-providers/{id}") => {
            operation.response("200", json("The provider", "IdentityProvider"))
        }
        ("PUT", "/identity-providers/{id}") => operation
            .request_body(Some(body("IdentityProviderChange")))
            .response("200", json("The changed provider", "IdentityProvider")),
        ("DELETE", "/identity-providers/{id}") => {
            operation.response("204", Response::new("The provider is gone"))
        }
        ("GET", "/households") => {
            operation.response("200", json("Every household by name", "AdminHouseholds"))
        }
        ("GET", "/accounts") => {
            operation.response("200", json("The people with an account", "AdminAccounts"))
        }
        ("POST", "/accounts/{id}/recovery-link") => operation.response(
            "201",
            json("The link, sent only this once", "CreatedRecoveryLink"),
        ),
        ("DELETE", "/accounts/{id}/recovery-link") => {
            operation.response("204", Response::new("The link no longer works"))
        }
        ("POST", "/me/device-setups") => operation
            .request_body(Some(body("DeviceSetupRequest")))
            .response(
                "201",
                json("The link, sent only this once", "CreatedDeviceSetup"),
            ),
        _ => operation,
    }
}

/// Whether the route documents bodies or responses of its own.
#[must_use]
pub(super) fn documents(method: &str, path: &str) -> bool {
    const ROUTES: [(&str, &str); 22] = [
        ("POST", "/me/device-setups"),
        ("GET", "/accounts"),
        ("POST", "/accounts/{id}/recovery-link"),
        ("DELETE", "/accounts/{id}/recovery-link"),
        ("POST", "/household/members/{id}/sign-out"),
        ("POST", "/me/sign-out"),
        ("GET", "/me/households"),
        ("GET", "/me/recovery-codes"),
        ("GET", "/household/members"),
        ("GET", "/household/former-members"),
        ("GET", "/household/join-rules"),
        ("POST", "/household/join-rules"),
        ("DELETE", "/household/join-rules/{id}"),
        ("POST", "/household/service-accounts"),
        ("POST", "/household/service-accounts/{id}/secret"),
        ("DELETE", "/household/service-accounts/{id}"),
        ("GET", "/household/audit/recoveries"),
        ("GET", "/identity-providers"),
        ("POST", "/identity-providers"),
        ("GET", "/identity-providers/{id}"),
        ("PUT", "/identity-providers/{id}"),
        ("DELETE", "/identity-providers/{id}"),
    ];
    ROUTES.contains(&(method, path))
}

/// The component schemas the documented routes reference.
#[must_use]
pub(super) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in vec![
        ("JoinRule", rule()),
        ("JoinRuleRequest", rule_request()),
        ("JoinRuleProvider", provider()),
        ("JoinRules", rules()),
        ("ServiceAccountRequest", account_request()),
        ("CreatedServiceAccount", created_account()),
        ("RotatedSecret", secret()),
        ("RecoveryCodeStatus", recovery_code_status()),
        ("RecoveryNamed", named()),
        ("RecoveryEntry", recovery()),
        ("RecoveryAudit", recovery_list()),
        ("HouseholdMember", household_member()),
        ("HouseholdMembers", household_members()),
        ("FormerHouseholdMember", former_member()),
        ("FormerHouseholdMembers", former_members()),
        ("SignOutRequest", sign_out_request()),
        ("MemberSignOutRequest", member_sign_out_request()),
        ("MyHousehold", my_household()),
        ("Restore", restore()),
        ("MyHouseholds", my_households()),
        ("AdminAccount", admin_account()),
        ("AdminAccounts", admin_accounts()),
        ("AdminHousehold", admin_household()),
        ("AdminHouseholds", admin_households()),
        ("CreatedRecoveryLink", created_recovery_link()),
        ("DeviceSetupRequest", device_setup_request()),
        ("CreatedDeviceSetup", created_device_setup()),
        ("IdentityProvider", identity_provider()),
        ("IdentityProviders", identity_providers()),
        ("IdentityProviderRequest", identity_provider_request()),
        ("IdentityProviderChange", identity_provider_change()),
    ] {
        components.schemas.insert(name.to_owned(), RefOr::T(schema));
    }
    components
}

/// A string schema.
fn text() -> Schema {
    Schema::Object(ObjectBuilder::new().schema_type(Type::String).build())
}

/// A nullable string schema.
fn nullable_text() -> Schema {
    Schema::Object(
        ObjectBuilder::new()
            .schema_type(SchemaType::Array(vec![Type::String, Type::Null]))
            .build(),
    )
}

/// A reference to the component `name`.
fn reference(name: &str) -> RefOr<Schema> {
    RefOr::Ref(Ref::from_schema_name(name))
}

/// The component `name`, or `null` when the value is gone.
fn nullable_reference(name: &str) -> RefOr<Schema> {
    let null = Schema::Object(ObjectBuilder::new().schema_type(Type::Null).build());
    RefOr::T(Schema::OneOf(
        OneOfBuilder::new().item(reference(name)).item(null).build(),
    ))
}

/// An inline schema.
fn inline(schema: Schema) -> RefOr<Schema> {
    RefOr::T(schema)
}

/// An object schema with `properties` and `required`, closed to unknown fields.
fn object(properties: &[(&str, RefOr<Schema>)], required: &[&str]) -> Schema {
    let mut builder = ObjectBuilder::new()
        .schema_type(Type::Object)
        .additional_properties(Some(AdditionalProperties::FreeForm(false)));
    for (name, schema) in properties {
        builder = builder.property(*name, schema.clone());
    }
    for name in required {
        builder = builder.required(*name);
    }
    Schema::Object(builder.build())
}

/// An array of the component `name`.
fn array_of(name: &str) -> RefOr<Schema> {
    RefOr::T(Schema::Array(Array::new(reference(name))))
}

/// A rule as the API returns it.
fn rule() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("provider_id", inline(text())),
            ("match_kind", inline(text())),
            ("claim", inline(nullable_text())),
            ("value", inline(text())),
            ("role", inline(text())),
            ("status", inline(text())),
        ],
        &["id", "provider_id", "match_kind", "value", "role", "status"],
    )
}

/// The rule-creation body.
fn rule_request() -> Schema {
    object(
        &[
            ("provider_id", inline(text())),
            ("match_kind", inline(text())),
            ("claim", inline(text())),
            ("value", inline(text())),
            ("role", inline(text())),
        ],
        &["provider_id", "match_kind", "value", "role"],
    )
}

/// A provider a rule may name.
fn provider() -> Schema {
    object(
        &[("id", inline(text())), ("display_name", inline(text()))],
        &["id", "display_name"],
    )
}

/// The join-rule list.
fn rules() -> Schema {
    object(
        &[
            ("items", array_of("JoinRule")),
            ("providers", array_of("JoinRuleProvider")),
        ],
        &["items", "providers"],
    )
}

/// The service-account creation body.
fn account_request() -> Schema {
    object(&[("role", inline(text()))], &["role"])
}

/// A created service account and its secret.
fn created_account() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("client_id", inline(text())),
            ("client_secret", inline(text())),
        ],
        &["id", "client_id", "client_secret"],
    )
}

/// A rotated secret.
fn secret() -> Schema {
    object(
        &[
            ("client_id", inline(text())),
            ("client_secret", inline(text())),
        ],
        &["client_id", "client_secret"],
    )
}

/// An account or provider named for display.
fn named() -> Schema {
    object(
        &[("id", inline(text())), ("display_name", inline(text()))],
        &["id", "display_name"],
    )
}

/// One recovery-audit entry.
fn recovery() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("account", nullable_reference("RecoveryNamed")),
            ("issued_by", nullable_reference("RecoveryNamed")),
            ("issued_at", inline(text())),
            ("used_at", inline(nullable_text())),
        ],
        &["id", "issued_at"],
    )
}

/// The recovery-audit list.
fn recovery_list() -> Schema {
    object(
        &[
            ("items", array_of("RecoveryEntry")),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items", "next_cursor"],
    )
}

/// A boolean schema.
fn flag() -> Schema {
    Schema::Object(ObjectBuilder::new().schema_type(Type::Boolean).build())
}

/// One member of the household, as `GET /household/members` lists it. `email` is always there and
/// null unless the caller manages the household's members.
///
/// `kind` is `person` or `service`. It is not required, so that a client of a newer
/// version still reads the list of a server that does not send it yet.
fn household_member() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("kind", inline(text())),
            ("username", inline(text())),
            ("display_name", inline(text())),
            ("email", inline(nullable_text())),
            ("role", inline(text())),
        ],
        &["id", "username", "display_name", "email", "role"],
    )
}

/// The household's members. The list is not paged: `next_cursor` is always null.
fn household_members() -> Schema {
    object(
        &[
            ("items", array_of("HouseholdMember")),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items", "next_cursor"],
    )
}

/// One of those who left, as `GET /household/former-members` names them.
fn former_member() -> Schema {
    object(
        &[("id", inline(text())), ("display_name", inline(text()))],
        &["id", "display_name"],
    )
}

/// Those who left or were removed. The list is not paged: `next_cursor` is always null.
fn former_members() -> Schema {
    object(
        &[
            ("items", array_of("FormerHouseholdMember")),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items", "next_cursor"],
    )
}

/// One household of the caller, as `GET /me/households` lists it.
fn my_household() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("name", inline(text())),
            ("role", inline(text())),
            ("current", inline(flag())),
            ("restores", inline(restores())),
        ],
        &["id", "name", "role", "current"],
    )
}

/// The restores of the instance, oldest first; `null` when it was never restored.
fn restores() -> Schema {
    Schema::Array(
        ArrayBuilder::new()
            .schema_type(SchemaType::Array(vec![Type::Array, Type::Null]))
            .items(reference("Restore"))
            .build(),
    )
}

/// One restore of the instance.
fn restore() -> Schema {
    object(
        &[("id", inline(text())), ("backup_taken_at", inline(text()))],
        &["id", "backup_taken_at"],
    )
}

/// The caller's households.
fn my_households() -> Schema {
    object(
        &[
            ("items", array_of("MyHousehold")),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items", "next_cursor"],
    )
}

/// An array of strings.
fn texts() -> Schema {
    Schema::Array(Array::new(text()))
}

/// A sign-in provider as the API returns it: never its client secret.
fn identity_provider() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("slug", inline(text())),
            ("display_name", inline(text())),
            ("issuer", inline(text())),
            ("client_id", inline(text())),
            ("has_client_secret", inline(flag())),
            ("scopes", inline(texts())),
            ("enabled", inline(flag())),
            ("allow_account_creation", inline(flag())),
            ("trusted_for_auto_join", inline(flag())),
        ],
        &[
            "id",
            "slug",
            "display_name",
            "issuer",
            "client_id",
            "has_client_secret",
            "scopes",
            "enabled",
            "allow_account_creation",
            "trusted_for_auto_join",
        ],
    )
}

/// The sign-in providers.
fn identity_providers() -> Schema {
    object(&[("items", array_of("IdentityProvider"))], &["items"])
}

/// The settings a provider's creation and change share.
fn provider_settings() -> Vec<(&'static str, RefOr<Schema>)> {
    vec![
        ("display_name", inline(text())),
        ("client_id", inline(text())),
        ("client_secret", inline(nullable_text())),
        ("scopes", inline(texts())),
        ("enabled", inline(flag())),
        ("allow_account_creation", inline(flag())),
        ("trusted_for_auto_join", inline(flag())),
    ]
}

/// The provider-creation body.
fn identity_provider_request() -> Schema {
    let mut properties = provider_settings();
    properties.push(("slug", inline(text())));
    properties.push(("issuer", inline(text())));
    object(
        &properties,
        &["slug", "display_name", "issuer", "client_id"],
    )
}

/// The provider-change body: an absent client secret stays, a `null` one is
/// removed.
fn identity_provider_change() -> Schema {
    object(
        &provider_settings(),
        &[
            "display_name",
            "client_id",
            "scopes",
            "enabled",
            "allow_account_creation",
            "trusted_for_auto_join",
        ],
    )
}

/// A person as the instance admin sees them.
fn admin_account() -> Schema {
    object(
        &[
            ("id", inline(text())),
            ("username", inline(text())),
            ("display_name", inline(text())),
            ("status", inline(text())),
            ("instance_admin", inline(flag())),
            ("recovery_link_expires_at", inline(nullable_text())),
        ],
        &["id", "username", "display_name", "status", "instance_admin"],
    )
}

/// A household as the instance admin sees it.
fn admin_household() -> Schema {
    object(
        &[("id", inline(text())), ("name", inline(text()))],
        &["id", "name"],
    )
}

/// Every household.
fn admin_households() -> Schema {
    object(
        &[
            ("items", array_of("AdminHousehold")),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items"],
    )
}

/// The people with an account.
fn admin_accounts() -> Schema {
    object(
        &[
            ("items", array_of("AdminAccount")),
            ("next_cursor", inline(nullable_text())),
        ],
        &["items"],
    )
}

/// A recovery link, in the one answer that carries it.
fn created_recovery_link() -> Schema {
    object(
        &[("url", inline(text())), ("expires_at", inline(text()))],
        &["url", "expires_at"],
    )
}

/// The device to set up: its name, the apps, the app passwords it replaces and the sign-in
/// (`sid`) that ends the link.
fn device_setup_request() -> Schema {
    let texts = || inline(Schema::Array(Array::new(inline(text()))));
    object(
        &[
            ("name", inline(text())),
            ("apps", texts()),
            ("replaces", texts()),
            ("session", inline(text())),
        ],
        &["name", "apps"],
    )
}

/// The link that sets up the device, also as a QR code, and when it stops working.
fn created_device_setup() -> Schema {
    object(
        &[
            ("url", inline(text())),
            ("qr_svg", inline(text())),
            ("expires_at", inline(text())),
        ],
        &["url", "qr_svg", "expires_at"],
    )
}

/// Whether a recovery code is left to use.
fn recovery_code_status() -> Schema {
    object(&[("unused", inline(flag()))], &["unused"])
}

/// The sign-out body: which device stays, and whether app passwords and
/// personal access tokens go too.
fn sign_out_request() -> Schema {
    object(
        &[
            ("keep_current", inline(flag())),
            ("revoke_app_credentials", inline(flag())),
        ],
        &[],
    )
}

/// The body of signing a member out: whether their app passwords and personal
/// access tokens for the household go too.
fn member_sign_out_request() -> Schema {
    object(&[("revoke_app_credentials", inline(flag()))], &[])
}

/// A required JSON body carrying the component `name`.
fn body(name: &str) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference(name))).into(),
    );
    body
}

/// A JSON response carrying the component `name`.
fn json(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(reference(name))).into(),
    );
    response
}

/// What the `{id}` in `path` is. Accounts are named by their full ID and everything else
/// by its UUID, and the wrong form is refused.
fn path_id(path: &str) -> Option<&'static str> {
    let (collection, _) = path.split_once("/{id}")?;
    Some(match collection {
        "/accounts" => {
            "The person's full ID, `stube:core:account:<uuid>`; the UUID alone is not found"
        }
        "/household/members" => {
            "The member's full ID, `stube:core:account:<uuid>`; the UUID alone is not found"
        }
        "/household/service-accounts" => {
            "The service account's full ID, `stube:core:account:<uuid>`; the UUID alone is refused"
        }
        "/household/invitations" => "The invitation's UUID",
        "/household/join-rules" => "The rule's UUID",
        "/identity-providers" => "The provider's UUID",
        "/me/app-passwords" => "The app password's UUID",
        "/me/federated-identities" => "The linked identity's UUID",
        "/me/passkeys" => "The passkey's UUID",
        "/me/sessions" => "The session's UUID",
        "/me/tokens" => "The token's UUID",
        _ => return None,
    })
}

/// The `{id}` path parameter.
fn id_parameter(description: &str) -> Parameter {
    let mut parameter = Parameter::new("id");
    parameter.parameter_in = ParameterIn::Path;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(text().into());
    parameter
}
