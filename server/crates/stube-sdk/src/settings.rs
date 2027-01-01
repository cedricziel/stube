//! Household and account settings: the schema a module declares and the effective
//! values a module reads (design D16).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};

use crate::BoxFuture;
use crate::FieldError;
use crate::conditional::{ETag, IfMatch};
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::problem::Problem;
use crate::scope::TxScope;

/// The settings schema a module contributes: one JSON Schema 2020-12 document for
/// household settings and one for the caller's account settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsSchema {
    household: Value,
    account: Value,
}

impl SettingsSchema {
    /// The two schema documents.
    #[must_use]
    pub const fn new(household: Value, account: Value) -> Self {
        Self { household, account }
    }

    /// The household settings schema.
    #[must_use]
    pub const fn household(&self) -> &Value {
        &self.household
    }

    /// The account settings schema.
    #[must_use]
    pub const fn account(&self) -> &Value {
        &self.account
    }
}

impl Contribution for SettingsSchema {
    const KIND: &'static str = "settings-schema";
}

/// A settings schema that does not compile or whose defaults do not validate.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("settings schema for `{module}`: {reason}")]
pub struct SettingsSchemaError {
    /// The contributing module.
    pub module: String,
    /// What is wrong, naming the offending key.
    pub reason: String,
}

/// A schema document compiled once at startup, with its defaults.
pub struct CompiledSection {
    defaults: Value,
    declared: BTreeSet<String>,
    validator: jsonschema::Validator,
}

impl CompiledSection {
    fn compile(module: &str, schema: &Value) -> Result<Self, SettingsSchemaError> {
        let mut document = schema.clone();
        if let Some(object) = document.as_object_mut() {
            object
                .entry("$schema")
                .or_insert_with(|| Value::from("https://json-schema.org/draft/2020-12/schema"));
        }
        jsonschema::meta::options()
            .validate(&document)
            .map_err(|error| SettingsSchemaError {
                module: module.to_owned(),
                reason: format!("not a JSON Schema 2020-12 document: {error}"),
            })?;
        let validator =
            jsonschema::validator_for(&document).map_err(|error| SettingsSchemaError {
                module: module.to_owned(),
                reason: format!("does not compile: {error}"),
            })?;
        let defaults = defaults(schema);
        let invalid: Vec<FieldError> = validator
            .iter_errors(&defaults)
            .map(|error| field_error(&error))
            .collect();
        if let Some(error) = invalid.first() {
            return Err(SettingsSchemaError {
                module: module.to_owned(),
                reason: format!(
                    "default for `{}` is invalid: {}",
                    error.pointer, error.detail
                ),
            });
        }
        let declared = schema["properties"]
            .as_object()
            .map_or_else(BTreeSet::new, |properties| {
                properties.keys().cloned().collect()
            });
        Ok(Self {
            defaults,
            declared,
            validator,
        })
    }

    /// The schema's defaults.
    #[must_use]
    pub const fn defaults(&self) -> &Value {
        &self.defaults
    }

    /// Whether the schema names `key` among its properties. A schema may accept others too.
    #[must_use]
    pub fn declares(&self, key: &str) -> bool {
        self.declared.contains(key)
    }

    /// The stored value merged over the defaults, or the defaults when the stored value
    /// no longer validates.
    #[must_use]
    pub fn effective(&self, stored: Option<&Value>) -> Value {
        let value = self.merged(stored);
        let errors = self.errors(&value);
        if errors.is_empty() {
            return value;
        }
        tracing::warn!(
            errors = ?errors,
            "stored settings no longer validate; using the defaults"
        );
        self.defaults.clone()
    }

    /// The stored value merged over the defaults, without the validity check of
    /// [`Self::effective`]: writers validate the merged document themselves.
    #[must_use]
    pub fn merged(&self, stored: Option<&Value>) -> Value {
        let mut value = self.defaults.clone();
        if let Some(stored) = stored {
            merge(&mut value, stored);
        }
        value
    }

    /// Checks `value` against the schema, pointing at each invalid key.
    ///
    /// # Errors
    ///
    /// Every invalid value.
    pub fn validate(&self, value: &Value) -> Result<(), Vec<FieldError>> {
        into_validation(self.errors(value))
    }

    fn errors(&self, value: &Value) -> Vec<FieldError> {
        self.validator
            .iter_errors(value)
            .map(|error| field_error(&error))
            .collect()
    }
}

impl std::fmt::Debug for CompiledSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledSection")
            .field("defaults", &self.defaults)
            .finish_non_exhaustive()
    }
}

/// Both compiled schema documents of one module.
#[derive(Debug)]
pub struct CompiledSettings {
    household: CompiledSection,
    account: CompiledSection,
}

impl CompiledSettings {
    /// Compiles both documents of `schema`, refusing a default that does not validate.
    ///
    /// # Errors
    ///
    /// A document that is not JSON Schema 2020-12, does not compile, or whose defaults
    /// do not validate.
    pub fn compile(module: &str, schema: &SettingsSchema) -> Result<Self, SettingsSchemaError> {
        Ok(Self {
            household: CompiledSection::compile(module, &schema.household)?,
            account: CompiledSection::compile(module, &schema.account)?,
        })
    }

    /// The compiled household schema.
    #[must_use]
    pub const fn household(&self) -> &CompiledSection {
        &self.household
    }

    /// The compiled account schema.
    #[must_use]
    pub const fn account(&self) -> &CompiledSection {
        &self.account
    }
}

/// The effective settings of one module for one household and, when the caller has an
/// account, one account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSettings {
    /// The household settings, defaults filled in.
    pub household: Value,
    /// The caller's account settings, defaults filled in.
    pub account: Value,
}

/// Settings a module reads through [`crate::ModuleCtx::settings`], bound to that
/// module.
pub trait Settings: Send + Sync {
    /// The effective household and account settings in `scope`.
    fn effective<'a>(
        &'a self,
        scope: &'a TxScope,
    ) -> BoxFuture<'a, Result<EffectiveSettings, Problem>>;
}

/// The instance settings schema a module contributes: one JSON Schema 2020-12 document
/// for the instance-wide settings document of that module (files design D25).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstanceSettingsSchema {
    schema: Value,
}

impl InstanceSettingsSchema {
    /// The schema document.
    #[must_use]
    pub const fn new(schema: Value) -> Self {
        Self { schema }
    }

    /// The schema document.
    #[must_use]
    pub const fn schema(&self) -> &Value {
        &self.schema
    }
}

impl Contribution for InstanceSettingsSchema {
    const KIND: &'static str = "instance-settings-schema";
}

/// One module's instance settings schema, compiled once at startup, with its defaults.
#[derive(Debug)]
pub struct CompiledInstanceSettings {
    section: CompiledSection,
}

impl CompiledInstanceSettings {
    /// Compiles `schema`, refusing a default that does not validate.
    ///
    /// # Errors
    ///
    /// A document that is not JSON Schema 2020-12, does not compile, or whose defaults
    /// do not validate.
    pub fn compile(
        module: &str,
        schema: &InstanceSettingsSchema,
    ) -> Result<Self, SettingsSchemaError> {
        Ok(Self {
            section: CompiledSection::compile(module, schema.schema())?,
        })
    }

    /// The schema's defaults.
    #[must_use]
    pub const fn defaults(&self) -> &Value {
        self.section.defaults()
    }

    /// The stored document merged over the defaults, or the defaults when the stored
    /// document no longer validates.
    #[must_use]
    pub fn effective(&self, stored: Option<&Value>) -> Value {
        self.section.effective(stored)
    }

    /// `document` merged over the defaults, without the fallback [`Self::effective`]
    /// applies: a `null` member keeps the default, as in household settings.
    #[must_use]
    pub fn merged(&self, document: &Value) -> Value {
        self.section.merged(Some(document))
    }

    /// Checks `document` against the schema, pointing at each invalid member.
    ///
    /// # Errors
    ///
    /// Every invalid value.
    pub fn validate(&self, document: &Value) -> Result<(), Vec<FieldError>> {
        self.section.validate(document)
    }
}

/// The instance settings document of a module with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InstanceDocument {
    /// The document, defaults filled in.
    pub value: Value,
    /// Its version, which follows from its content.
    pub version: ETag,
}

impl InstanceDocument {
    /// The document `value`.
    #[must_use]
    pub fn new(value: Value) -> Self {
        let version = Self::version_of(&value);
        Self { value, version }
    }

    /// The version of the document `value`.
    #[must_use]
    pub fn version_of(value: &Value) -> ETag {
        // `serde_json::Map` keeps its keys sorted, so equal documents give equal bytes.
        let digest = Sha256::digest(value.to_string());
        let bytes = digest.first_chunk().copied().unwrap_or_default();
        ETag::strong(u64::from_be_bytes(bytes))
    }
}

/// What a server admin did, for the audit log that only server admins read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceAuditEntry {
    action: &'static str,
    object_id: String,
    details: Value,
}

impl InstanceAuditEntry {
    /// `action`, such as `mount.households`, done to the module's object `object_id`.
    /// `details` is a type of the module that holds no secret, never the request itself.
    ///
    /// # Errors
    ///
    /// `internal` when `details` does not serialize to a JSON object.
    pub fn new(
        action: &'static str,
        object_id: impl Into<String>,
        details: &impl Serialize,
    ) -> Result<Self, Problem> {
        let details = serde_json::to_value(details).map_err(|error| Problem::internal(&error))?;
        if !details.is_object() {
            return Err(Problem::internal(&std::io::Error::other(
                "the details of an audit entry are no JSON object",
            )));
        }
        Ok(Self {
            action,
            object_id: object_id.into(),
            details,
        })
    }

    /// What was done.
    #[must_use]
    pub const fn action(&self) -> &'static str {
        self.action
    }

    /// What it was done to.
    #[must_use]
    pub fn object_id(&self) -> &str {
        &self.object_id
    }

    /// What the module says about it.
    #[must_use]
    pub const fn details(&self) -> &Value {
        &self.details
    }
}

/// Instance settings a module reads and writes through
/// [`crate::ModuleCtx::instance_settings`], bound to that module: it only ever reaches the
/// calling module's own document.
pub trait InstanceSettings: Send + Sync {
    /// The module's own document, defaults filled in and cached for five seconds.
    fn get(&self) -> BoxFuture<'_, Result<Value, Problem>>;

    /// Replaces the module's own document with `value`, which must match the module's
    /// [`InstanceSettingsSchema`]; only an `instance:admin` principal may write.
    fn put<'a>(
        &'a self,
        principal: &'a crate::Principal,
        value: &'a Value,
    ) -> BoxFuture<'a, Result<Value, Problem>>;

    /// Applies a JSON Merge Patch (RFC 7396) to the module's own document in one store
    /// transaction, so a concurrent patch of another member is never lost, and returns
    /// the stored document. Only an `instance:admin` principal may write; the merged
    /// document must match the module's [`InstanceSettingsSchema`].
    fn patch<'a>(
        &'a self,
        principal: &'a crate::Principal,
        patch: &'a Value,
    ) -> BoxFuture<'a, Result<Value, Problem>>;

    /// The module's own document as stored now, with its version: what an admin sees
    /// before a change.
    fn current(&self) -> BoxFuture<'_, Result<InstanceDocument, Problem>>;

    /// Like [`Self::patch`], but only while the document is at the version `if_match`
    /// names (`precondition-failed` otherwise), and with `entry` in the server's audit
    /// log. Both are written in one transaction, or neither.
    fn change<'a>(
        &'a self,
        principal: &'a crate::Principal,
        patch: &'a Value,
        if_match: &'a IfMatch,
        entry: &'a InstanceAuditEntry,
    ) -> BoxFuture<'a, Result<InstanceDocument, Problem>>;

    /// The id of the newest restore of the server's database, `None` when there was none.
    /// What a document says about this computer may be wrong after another one.
    fn last_restore(&self) -> BoxFuture<'_, Result<Option<String>, Problem>>;
}

/// Checks that every contributed schema compiles and its defaults validate.
#[derive(Debug)]
pub struct SettingsSchemaValidator;

impl ContributionValidator for SettingsSchemaValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        validate_schemas(all, |module, schema| {
            CompiledSettings::compile(module, schema).map(|_| ())
        })
    }
}

/// Checks that every contributed instance settings schema compiles and its defaults
/// validate (files design D25).
#[derive(Debug)]
pub struct InstanceSettingsSchemaValidator;

impl ContributionValidator for InstanceSettingsSchemaValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        validate_schemas(all, |module, schema| {
            CompiledInstanceSettings::compile(module, schema).map(|_| ())
        })
    }
}

/// Reports each schema of kind `T` that a module contributed twice, or that does not
/// compile.
fn validate_schemas<T: Contribution>(
    all: &AllContributions,
    compile: impl Fn(&'static str, &T) -> Result<(), SettingsSchemaError>,
) -> Result<(), Vec<ContributionError>> {
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    for (module, schema) in all.get::<T>() {
        if !seen.insert(module) {
            errors.push(ContributionError {
                modules: vec![module],
                kind: T::KIND,
                item: module.to_owned(),
                reason: "contributed more than once".to_owned(),
            });
            continue;
        }
        if let Err(error) = compile(module, schema) {
            errors.push(ContributionError {
                modules: vec![module],
                kind: T::KIND,
                item: module.to_owned(),
                reason: error.reason,
            });
        }
    }
    into_result(errors)
}

/// The defaults a schema document declares: every property's `default`, recursing into
/// nested objects that carry one of their own.
fn defaults(schema: &Value) -> Value {
    let mut values = Map::new();
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (key, property) in properties {
            if let Some(default) = property.get("default") {
                values.insert(key.clone(), default.clone());
            } else if property.get("properties").is_some() {
                let nested = defaults(property);
                if nested.as_object().is_some_and(|object| !object.is_empty()) {
                    values.insert(key.clone(), nested);
                }
            }
        }
    }
    Value::Object(values)
}

/// Deep-merges `stored` over `defaults`; a null member keeps the default.
fn merge(defaults: &mut Value, stored: &Value) {
    let (Value::Object(base), Value::Object(stored)) = (defaults, stored) else {
        return;
    };
    for (key, value) in stored {
        match value {
            Value::Null => {}
            Value::Object(_) if base.get(key).is_some_and(Value::is_object) => {
                if let Some(base) = base.get_mut(key) {
                    merge(base, value);
                }
            }
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// The JSON pointer of the member that failed validation, naming the offending property
/// when the schema reports its container (a missing required property, an unexpected one).
fn field_error(error: &jsonschema::ValidationError<'_>) -> FieldError {
    let member = match error.kind() {
        jsonschema::error::ValidationErrorKind::Required { property } => property.as_str(),
        jsonschema::error::ValidationErrorKind::AdditionalProperties { unexpected }
        | jsonschema::error::ValidationErrorKind::UnevaluatedProperties { unexpected } => {
            unexpected.first().map(String::as_str)
        }
        _ => None,
    };
    let instance = error.instance_path().to_string();
    let pointer = match member {
        Some(member) => format!(
            "{instance}/{}",
            member.replace('~', "~0").replace('/', "~1")
        ),
        None => instance,
    };
    FieldError::new(pointer, error.to_string())
}

fn into_validation(errors: Vec<FieldError>) -> Result<(), Vec<FieldError>> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn calendar() -> SettingsSchema {
        SettingsSchema::new(
            json!({
                "type": "object",
                "properties": {
                    "default_view": {"type": "string", "enum": ["day", "week", "month"], "default": "month"},
                    "week_start": {"type": "string", "enum": ["monday", "sunday"], "default": "monday"}
                }
            }),
            json!({
                "type": "object",
                "properties": {
                    "default_view": {"type": "string", "enum": ["day", "week", "month"], "default": "day"},
                    "time_zone": {"type": "string", "default": "UTC"}
                }
            }),
        )
    }

    #[test]
    fn the_details_of_an_audit_entry_are_an_object() {
        assert!(InstanceAuditEntry::new("mount.added", "a", &json!({"label": "Films"})).is_ok());
        for details in [json!("Films"), json!(["Films"]), json!(null), json!(1)] {
            assert!(InstanceAuditEntry::new("mount.added", "a", &details).is_err());
        }
    }

    #[test]
    fn defaults_are_collected_and_validated() {
        let compiled = CompiledSettings::compile("calendar", &calendar()).unwrap();

        assert_eq!(
            compiled.household().defaults(),
            &json!({"default_view": "month", "week_start": "monday"})
        );
    }

    #[test]
    fn invalid_default_names_the_key() {
        let schema = SettingsSchema::new(
            json!({"type": "object", "properties": {
                "week_start": {"type": "string", "enum": ["monday"], "default": "Funday"}
            }}),
            json!({"type": "object"}),
        );

        let error = CompiledSettings::compile("calendar", &schema).unwrap_err();

        assert!(error.reason.contains("/week_start"), "{error}");
    }

    #[test]
    fn invalid_stored_value_falls_back_to_defaults() {
        let compiled = CompiledSettings::compile("calendar", &calendar()).unwrap();

        let effective = compiled
            .household()
            .effective(Some(&json!({"week_start": "Funday"})));

        assert_eq!(
            effective,
            json!({"default_view": "month", "week_start": "monday"})
        );
    }

    fn mount_schema() -> InstanceSettingsSchema {
        InstanceSettingsSchema::new(json!({
            "type": "object",
            "properties": {
                "mounts": {
                    "type": "object",
                    "default": {},
                    "additionalProperties": {"type": "array", "items": {"type": "string"}}
                }
            },
            "additionalProperties": false
        }))
    }

    #[test]
    fn instance_settings_fill_defaults_and_point_at_invalid_members() {
        let compiled = CompiledInstanceSettings::compile("files", &mount_schema()).unwrap();

        assert_eq!(compiled.effective(None), json!({"mounts": {}}));
        assert_eq!(
            compiled.effective(Some(&json!({"mounts": {"home": ["*"]}}))),
            json!({"mounts": {"home": ["*"]}})
        );

        let errors = compiled
            .validate(&json!({"mounts": "not an object"}))
            .unwrap_err();
        assert_eq!(errors[0].pointer, "/mounts");
    }

    #[test]
    fn invalid_instance_settings_default_names_the_key() {
        let schema = InstanceSettingsSchema::new(json!({
            "type": "object",
            "properties": {"limit": {"type": "integer", "default": "lots"}}
        }));

        let error = CompiledInstanceSettings::compile("files", &schema).unwrap_err();

        assert!(error.reason.contains("/limit"), "{error}");
    }

    #[test]
    fn missing_or_unexpected_members_are_pointed_at() {
        let schema = InstanceSettingsSchema::new(json!({
            "type": "object",
            "properties": {
                "mount": {
                    "type": "object",
                    "required": ["households"],
                    "properties": {"households": {"type": "array"}}
                }
            },
            "additionalProperties": false
        }));
        let compiled = CompiledInstanceSettings::compile("files", &schema).unwrap();

        let missing = compiled.validate(&json!({"mount": {}})).unwrap_err();
        assert_eq!(missing[0].pointer, "/mount/households", "{missing:?}");

        let unexpected = compiled.validate(&json!({"extra": 1})).unwrap_err();
        assert_eq!(unexpected[0].pointer, "/extra", "{unexpected:?}");
    }

    #[test]
    fn explicit_null_takes_the_default_and_readers_agree() {
        let schema = InstanceSettingsSchema::new(json!({
            "type": "object",
            "properties": {
                "greeting": {"type": ["string", "null"], "default": "hi"}
            }
        }));
        let compiled = CompiledInstanceSettings::compile("files", &schema).unwrap();
        let written = json!({"greeting": null});

        let stored = compiled.merged(&written);

        assert_eq!(
            stored,
            json!({"greeting": "hi"}),
            "a null takes the default"
        );
        assert_eq!(compiled.effective(Some(&written)), stored);
    }
}
