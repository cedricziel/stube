//! Household and account settings: the schema a module declares and the effective
//! values a module reads (design D16).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::BoxFuture;
use crate::FieldError;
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
        Ok(Self {
            defaults,
            validator,
        })
    }

    /// The schema's defaults.
    #[must_use]
    pub const fn defaults(&self) -> &Value {
        &self.defaults
    }

    /// The stored value merged over the defaults, or the defaults when the stored value
    /// no longer validates.
    #[must_use]
    pub fn effective(&self, stored: Option<&Value>) -> Value {
        let mut value = self.defaults.clone();
        if let Some(stored) = stored {
            merge(&mut value, stored);
        }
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

/// Checks that every contributed schema compiles and its defaults validate.
#[derive(Debug)]
pub struct SettingsSchemaValidator;

impl ContributionValidator for SettingsSchemaValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut seen = BTreeSet::new();
        let mut errors = Vec::new();
        for (module, schema) in all.get::<SettingsSchema>() {
            if !seen.insert(module) {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SettingsSchema::KIND,
                    item: module.to_owned(),
                    reason: "contributed more than once".to_owned(),
                });
                continue;
            }
            if let Err(error) = CompiledSettings::compile(module, schema) {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SettingsSchema::KIND,
                    item: module.to_owned(),
                    reason: error.reason,
                });
            }
        }
        into_result(errors)
    }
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

/// The JSON pointer a validation error points at, naming a missing required property
/// rather than the object that lacks it.
fn field_error(error: &jsonschema::ValidationError<'_>) -> FieldError {
    let instance = error.instance_path().to_string();
    let pointer = if !instance.is_empty() {
        instance
    } else if error.schema_path().to_string() == "/required"
        && let Some(name) = error
            .to_string()
            .strip_prefix('"')
            .and_then(|rest| rest.split('"').next())
    {
        format!("/{}", name.replace('~', "~0").replace('/', "~1"))
    } else {
        String::new()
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
}
