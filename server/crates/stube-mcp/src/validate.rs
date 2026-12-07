//! The rules every MCP contribution must satisfy before the server starts (mcp-host
//! design D3, "Validation"): naming, annotations, exposure, schemas and duplicates.
//!
//! The validator collects every error instead of stopping at the first, and startup
//! aborts if any were found (core-foundation's contribution collection).

use std::collections::BTreeMap;

use stube_sdk::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator,
};
use stube_sdk::mcp::{Exposure, ParityExemption, PromptSpec, ResourceSpec, ToolSpec};

/// The longest tool or prompt name, including the module prefix.
pub const MAX_NAME: usize = 64;
/// The property the host adds to every writable tool's input schema.
pub const RESERVED_PROPERTY: &str = "idempotency_key";

/// Checks module tools.
#[derive(Debug)]
pub struct ToolValidator;

/// Checks module resources.
#[derive(Debug)]
pub struct ResourceValidator;

/// Checks module prompts.
#[derive(Debug)]
pub struct PromptValidator;

/// Checks that every parity exemption names a contributed tool.
#[derive(Debug)]
pub struct ExemptionValidator;

impl ContributionValidator for ToolValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        let mut seen: BTreeMap<String, &'static str> = BTreeMap::new();
        for (module, tool) in all.get::<ToolSpec>() {
            let name = format!("{module}_{}", tool.action);
            let mut reject = |reason: String| {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: ToolSpec::KIND,
                    item: name.clone(),
                    reason,
                });
            };
            if !is_action(&tool.action) {
                reject(format!(
                    "`{}` is not a snake_case action (`[a-z][a-z0-9_]*`)",
                    tool.action
                ));
            }
            if name.len() > MAX_NAME {
                reject(format!("the name is longer than {MAX_NAME} characters"));
            }
            if name.starts_with("core_") && module != stube_sdk::CORE_ID {
                reject("the `core_` prefix belongs to the core".to_owned());
            }
            if seen.insert(name.clone(), module).is_some() {
                reject("the name is contributed more than once".to_owned());
            }
            if tool.annotations.contradict() {
                reject("a tool cannot be read-only and destructive".to_owned());
            }
            if tool.exposure != Exposure::Internal && !tool.annotations.destructive {
                reject(format!(
                    "exposure `{}` needs `destructiveHint`",
                    tool.exposure
                ));
            }
            if let Some(reason) = schema_problem(&tool.input_schema, true) {
                reject(format!("input schema: {reason}"));
            }
            if let Some(reason) = schema_problem(&tool.output_schema, false) {
                reject(format!("output schema: {reason}"));
            }
        }
        collect(errors)
    }
}

impl ContributionValidator for ResourceValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        let mut seen: BTreeMap<String, &'static str> = BTreeMap::new();
        for (module, resource) in all.get::<ResourceSpec>() {
            let key = format!("{module}/{}", resource.type_name);
            if !is_action(&resource.type_name) {
                errors.push(error(
                    module,
                    ResourceSpec::KIND,
                    key.clone(),
                    "a type name is `[a-z][a-z0-9_]*`",
                ));
            }
            if seen.insert(key.clone(), module).is_some() {
                errors.push(error(
                    module,
                    ResourceSpec::KIND,
                    key.clone(),
                    "the type is contributed more than once",
                ));
            }
        }
        collect(errors)
    }
}

impl ContributionValidator for PromptValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        let mut seen: BTreeMap<String, &'static str> = BTreeMap::new();
        for (module, prompt) in all.get::<PromptSpec>() {
            let name = format!("{module}_{}", prompt.action);
            if !is_action(&prompt.action) {
                errors.push(error(
                    module,
                    PromptSpec::KIND,
                    name.clone(),
                    "the action is not `[a-z][a-z0-9_]*`",
                ));
            }
            if name.len() > MAX_NAME {
                errors.push(error(
                    module,
                    PromptSpec::KIND,
                    name.clone(),
                    format!("the name is longer than {MAX_NAME} characters"),
                ));
            }
            if seen.insert(name.clone(), module).is_some() {
                errors.push(error(
                    module,
                    PromptSpec::KIND,
                    name.clone(),
                    "the name is contributed more than once",
                ));
            }
        }
        collect(errors)
    }
}

impl ContributionValidator for ExemptionValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let tools: BTreeMap<String, ()> = all
            .get::<ToolSpec>()
            .map(|(module, tool)| (format!("{module}_{}", tool.action), ()))
            .collect();
        let mut errors = Vec::new();
        for (module, exemption) in all.get::<ParityExemption>() {
            if !tools.contains_key(&exemption.tool) {
                errors.push(error(
                    module,
                    ParityExemption::KIND,
                    exemption.tool.clone(),
                    "the exemption names no contributed tool",
                ));
            }
        }
        collect(errors)
    }
}

fn error(
    module: &'static str,
    kind: &'static str,
    item: String,
    reason: impl Into<String>,
) -> ContributionError {
    ContributionError {
        modules: vec![module],
        kind,
        item,
        reason: reason.into(),
    }
}

fn collect(errors: Vec<ContributionError>) -> Result<(), Vec<ContributionError>> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Whether `action` matches `[a-z][a-z0-9_]*`.
fn is_action(action: &str) -> bool {
    let mut chars = action.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Why `schema` is not a JSON Schema 2020-12 document fit to publish, if it is not.
fn schema_problem(schema: &serde_json::Value, is_input: bool) -> Option<String> {
    let Some(object) = schema.as_object() else {
        return Some("the schema is not an object".to_owned());
    };
    if is_input && object.get("type").and_then(|t| t.as_str()) != Some("object") {
        return Some("the root type must be `object`".to_owned());
    }
    if let Some(reference) = external_ref(schema) {
        return Some(format!("`$ref` leaves the document: {reference}"));
    }
    if is_input {
        let reserved = object
            .get("properties")
            .and_then(|p| p.as_object())
            .is_some_and(|p| p.contains_key(RESERVED_PROPERTY));
        if reserved {
            return Some(format!("`{RESERVED_PROPERTY}` is reserved for the host"));
        }
    }
    let mut document = schema.clone();
    if let Some(object) = document.as_object_mut() {
        // The published schema carries no `$schema`, but validation needs the draft.
        object.insert(
            "$schema".to_owned(),
            serde_json::json!("https://json-schema.org/draft/2020-12/schema"),
        );
    }
    match jsonschema::meta::options().validate(&document) {
        Ok(()) => None,
        Err(error) => Some(format!("not a JSON Schema 2020-12 document: {error}")),
    }
}

/// The first `$ref` that is not a fragment of this document.
fn external_ref(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(|r| r.as_str())
                && !reference.starts_with('#')
            {
                return Some(reference.to_owned());
            }
            object.values().find_map(external_ref)
        }
        serde_json::Value::Array(items) => items.iter().find_map(external_ref),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_sdk::contributions::{ContributionError, Contributions, Validators, collect};
    use stube_sdk::mcp::{PromptSpec, ToolAnnotations, ToolSpec};
    use stube_sdk::{Capability, Manifest, Module, ModuleError, ModulesConfig, Registry};

    use super::*;

    /// One module contributing `tools`, `resources` and `prompts`.
    struct Part {
        id: &'static str,
        tools: Vec<ToolSpec>,
        resources: Vec<ResourceSpec>,
        prompts: Vec<PromptSpec>,
    }

    impl Module for Part {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.id, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Mcp])
        }

        fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
            for tool in self.tools.clone() {
                contributions.add(tool);
            }
            for resource in self.resources.clone() {
                contributions.add(resource);
            }
            for prompt in self.prompts.clone() {
                contributions.add(prompt);
            }
            Ok(())
        }
    }

    fn valid(action: &str) -> ToolSpec {
        ToolSpec::builder(action, "Title", "Does a thing")
            .input_schema(json!({"type": "object"}))
            .output_schema(json!({"type": "object"}))
            .annotations(ToolAnnotations::new(false, false, true, false))
            .build()
            .unwrap()
    }

    /// The errors validating `parts`.
    fn errors(parts: Vec<Part>) -> Vec<ContributionError> {
        let mut registry = Registry::default();
        registry.provide(Capability::Mcp);
        for part in parts {
            registry.register(Box::new(part)).unwrap();
        }
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        validators
            .register::<ToolSpec>(Box::new(ToolValidator))
            .unwrap();
        validators
            .register::<ResourceSpec>(Box::new(ResourceValidator))
            .unwrap();
        validators
            .register::<PromptSpec>(Box::new(PromptValidator))
            .unwrap();
        validators
            .register::<ParityExemption>(Box::new(ExemptionValidator))
            .unwrap();
        collect(&order, &validators).err().unwrap_or_default()
    }

    fn part(tools: Vec<ToolSpec>) -> Part {
        Part {
            id: "demo",
            tools,
            resources: Vec::new(),
            prompts: Vec::new(),
        }
    }

    #[test]
    fn accepts_a_well_formed_tool() {
        assert_eq!(errors(vec![part(vec![valid("list")])]).len(), 0);
    }

    #[test]
    fn rejects_duplicate_tool() {
        let errors = errors(vec![part(vec![valid("list"), valid("list")])]);

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains("more than once"), "{errors:?}");
    }

    #[test]
    fn rejects_contradictory_annotations() {
        let mut tool = valid("remove");
        tool.annotations = ToolAnnotations::new(true, true, true, false);

        let errors = errors(vec![part(vec![tool])]);

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains("read-only and destructive"));
    }

    #[test]
    fn rejects_exposing_tool_without_destructive() {
        let mut tool = valid("publish");
        tool.exposure = Exposure::ExposesOutsideHousehold;

        let errors = errors(vec![part(vec![tool])]);

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains("destructiveHint"));
    }

    #[test]
    fn rejects_external_ref() {
        let mut tool = valid("list");
        tool.input_schema = json!({
            "type": "object",
            "properties": {"x": {"$ref": "https://example.com/s.json"}},
        });

        let errors = errors(vec![part(vec![tool])]);

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains("leaves the document"));
    }

    #[test]
    fn rejects_reserved_idempotency_key() {
        let mut tool = valid("create");
        tool.input_schema = json!({
            "type": "object",
            "properties": {"idempotency_key": {"type": "string"}},
        });

        let errors = errors(vec![part(vec![tool])]);

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains("reserved"));
    }

    #[test]
    fn collects_every_error_before_failing() {
        let mut first = valid("Bad Action");
        first.annotations = ToolAnnotations::new(true, true, true, false);
        let mut second = valid("create");
        second.input_schema = json!({"type": "array"});

        let errors = errors(vec![part(vec![first, second])]);

        // The bad action, the contradiction and the non-object root all surface.
        assert!(errors.len() >= 3, "{errors:?}");
    }
}
