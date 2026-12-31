//! The JSON Schemas that a component declares.
//!
//! The server evaluates them itself, outside the limits of the component. So a component may
//! only use keywords that look at each value of an input once.

use serde_json::Value;

/// The length of one schema, in bytes.
const LENGTH: usize = 16 * 1024;
/// The entries of one list in a schema, such as `required` or `enum`.
const ENTRIES: usize = 100;

/// A schema of an object, with its compiled form.
pub(crate) struct ObjectSchema {
    pub(crate) document: Value,
    validator: jsonschema::Validator,
}

impl ObjectSchema {
    pub(crate) fn read(text: &str) -> Result<Self, String> {
        if text.len() > LENGTH {
            return Err(format!("is longer than {LENGTH} bytes"));
        }
        let document: Value =
            serde_json::from_str(text).map_err(|error| format!("is not JSON: {error}"))?;
        if document["type"] != "object" {
            return Err("does not describe an object".to_owned());
        }
        check(&document)?;
        let validator = jsonschema::validator_for(&document)
            .map_err(|error| format!("is not valid: {error}"))?;
        Ok(Self {
            document,
            validator,
        })
    }

    /// The first violation. Listing all of them could take far more memory than the value.
    pub(crate) fn check<'a>(
        &self,
        value: &'a Value,
    ) -> Result<(), jsonschema::ValidationError<'a>> {
        self.validator.validate(value)
    }
}

fn check(schema: &Value) -> Result<(), String> {
    let Some(keywords) = schema.as_object() else {
        return schema
            .is_boolean()
            .then_some(())
            .ok_or_else(|| "has a part that is not a schema".to_owned());
    };
    for (keyword, value) in keywords {
        match keyword.as_str() {
            "properties" => value
                .as_object()
                .into_iter()
                .flat_map(|properties| properties.values())
                .try_for_each(check)?,
            "items" | "additionalProperties" => check(value)?,
            "type" | "required" | "enum" => {
                if value.as_array().is_some_and(|list| list.len() > ENTRIES) {
                    return Err(format!("has more than {ENTRIES} entries in `{keyword}`"));
                }
            }
            "title" | "description" | "default" | "examples" | "const" | "minimum" | "maximum"
            | "exclusiveMinimum" | "exclusiveMaximum" | "minLength" | "maxLength" | "minItems"
            | "maxItems" => {}
            _ => return Err(format!("uses `{keyword}`, which modules cannot use")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn refusal(property: &Value) -> String {
        let schema = json!({"type": "object", "properties": {"a": {"items": property}}});
        ObjectSchema::read(&schema.to_string())
            .err()
            .unwrap_or_default()
    }

    #[test]
    fn keywords_that_can_repeat_work_are_refused() {
        for keyword in [
            "$ref",
            "$dynamicRef",
            "$defs",
            "allOf",
            "anyOf",
            "oneOf",
            "not",
            "if",
            "pattern",
            "patternProperties",
            "uniqueItems",
            "contains",
            "prefixItems",
        ] {
            assert!(
                refusal(&json!({keyword: {}})).contains(keyword),
                "{keyword}"
            );
        }
        let escaped = r##"{"type": "object", "properties": {"a": {"\u0024ref": "#"}}}"##;
        assert!(ObjectSchema::read(escaped).is_err());
        assert!(refusal(&json!({"enum": vec![1; 101]})).contains("enum"));
        assert!(refusal(&json!({"title": "x".repeat(LENGTH)})).contains("longer"));
        assert_eq!(refusal(&json!({"enum": ["a", null], "minLength": 1})), "");
    }
}
