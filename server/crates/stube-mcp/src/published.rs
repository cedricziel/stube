//! Output schemas as connected clients see them (mcp-host design D3).
//!
//! A client keeps the tool list it once read and checks later answers against it. A closed
//! schema would make it refuse every answer that gained a field in an update, so the
//! published schema allows fields it does not name. The host checks its own answers against
//! the schema the tool declared, as it is.

use serde_json::{Map, Value};

/// Keywords whose value maps names to schemas.
const NAMED: [&str; 4] = [
    "properties",
    "patternProperties",
    "dependentSchemas",
    "$defs",
];
/// Keywords whose value is a schema or a list of schemas. `not` and `if` are left out:
/// opening them would change which answers the schema accepts in the wrong direction.
const NESTED: [&str; 9] = [
    "items",
    "prefixItems",
    "contains",
    "additionalProperties",
    "allOf",
    "anyOf",
    "oneOf",
    "then",
    "else",
];

/// `schema` without the keywords that forbid undeclared fields.
pub(crate) fn output(schema: &Map<String, Value>) -> Map<String, Value> {
    let mut schema = schema.clone();
    open(&mut schema);
    schema
}

fn open(schema: &mut Map<String, Value>) {
    for closing in ["additionalProperties", "unevaluatedProperties"] {
        if schema.get(closing) == Some(&Value::Bool(false)) {
            schema.remove(closing);
        }
    }
    for keyword in NAMED {
        if let Some(Value::Object(named)) = schema.get_mut(keyword) {
            named.values_mut().for_each(open_value);
        }
    }
    // Schemas taken from the `OpenAPI` document keep their references into it.
    if let Some(Value::Object(named)) = schema
        .get_mut("components")
        .and_then(|components| components.get_mut("schemas"))
    {
        named.values_mut().for_each(open_value);
    }
    for keyword in NESTED {
        match schema.get_mut(keyword) {
            Some(Value::Array(schemas)) => schemas.iter_mut().for_each(open_value),
            Some(nested) => open_value(nested),
            None => {}
        }
    }
    // Two opened branches can both accept one answer, which `oneOf` would refuse.
    if let Some(branches) = schema.remove("oneOf") {
        schema.entry("anyOf").or_insert(branches);
    }
}

fn open_value(schema: &mut Value) {
    if let Value::Object(schema) = schema {
        open(schema);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    fn published(schema: &Value) -> Value {
        Value::Object(super::output(schema.as_object().unwrap()))
    }

    #[test]
    fn an_added_field_is_accepted_at_every_depth() {
        let closed = json!({
            "type": "object", "additionalProperties": false, "required": ["items"],
            "properties": {
                "items": {"type": "array", "items": {"$ref": "#/$defs/item"}},
                "owner": {"$ref": "#/components/schemas/Owner"},
            },
            "components": {"schemas": {"Owner": {
                "type": "object", "additionalProperties": false, "properties": {},
            }}},
            "$defs": {"item": {
                "type": "object", "unevaluatedProperties": false,
                "properties": {"id": {"type": "string"}},
            }},
        });
        let answer = json!({"items": [{"id": "a", "new": 1}], "owner": {"new": 2}, "new": 3});

        assert!(!jsonschema::is_valid(&closed, &answer));
        assert!(jsonschema::is_valid(&published(&closed), &answer));
    }

    #[test]
    fn declared_fields_stay_checked() {
        let open = published(&json!({
            "type": "object", "additionalProperties": false, "required": ["id"],
            "properties": {"id": {"type": "string"}},
        }));

        assert!(!jsonschema::is_valid(&open, &json!({"id": 1})));
        assert!(!jsonschema::is_valid(&open, &json!({"new": 1})));
    }

    #[test]
    fn alternatives_that_differ_by_a_field_still_match() {
        let branch = |fields: Value| json!({"type": "object", "additionalProperties": false, "properties": fields});
        let closed = json!({"oneOf": [branch(json!({"a": {}})), branch(json!({"b": {}}))]});

        assert!(jsonschema::is_valid(&published(&closed), &json!({"a": 1})));
    }

    #[test]
    fn maps_and_plain_data_are_left_alone() {
        let schema = json!({
            "type": "object",
            "additionalProperties": {"type": "integer"},
            "properties": {
                "additionalProperties": {"const": {"additionalProperties": false}},
            },
        });

        assert_eq!(published(&schema), schema);
    }
}
