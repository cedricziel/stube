//! The compiled schema (design D2): every declared object type, namespaced by the
//! contributing module, validated once at startup.

use std::collections::BTreeMap;
use std::fmt;

use stube_sdk::authz::{AuthzTypeDef, PermissionDef, RelationDef, is_valid_type_name};

/// The module id of the core, the only one that may declare `core/*` types.
pub const CORE_MODULE: &str = "core";

/// One problem with one module's declaration; startup reports all of them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("module `{module}`, authz type `{type_name}`: {message}")]
pub struct SchemaError {
    /// The contributing module.
    pub module: String,
    /// The type as declared (`<module>/<name>` when the name is valid).
    pub type_name: String,
    /// What is wrong.
    pub message: String,
}

/// A declared object type, registered as `<module>/<name>`.
#[derive(Debug, Clone)]
pub struct CompiledType {
    name: String,
    module: String,
    def: AuthzTypeDef,
}

impl CompiledType {
    /// The full type name, e.g. `files/folder`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The module that declared it.
    #[must_use]
    pub fn module(&self) -> &str {
        &self.module
    }

    /// The relation called `name`.
    #[must_use]
    pub fn relation(&self, name: &str) -> Option<&RelationDef> {
        self.def.find_relation(name)
    }

    /// The permission called `name`.
    #[must_use]
    pub fn permission(&self, name: &str) -> Option<&PermissionDef> {
        self.def.find_permission(name)
    }

    /// The declaration.
    #[must_use]
    pub const fn def(&self) -> &AuthzTypeDef {
        &self.def
    }
}

/// Every declared object type, by full name.
#[derive(Debug, Clone, Default)]
pub struct CompiledSchema {
    types: BTreeMap<String, CompiledType>,
}

impl CompiledSchema {
    /// The type called `name` (e.g. `files/folder`).
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&CompiledType> {
        self.types.get(name)
    }

    /// Every type, by name.
    pub fn types(&self) -> impl Iterator<Item = &CompiledType> {
        self.types.values()
    }
}

impl fmt::Display for CompiledSchema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.types.keys().map(String::as_str).collect();
        write!(f, "authz schema [{}]", names.join(", "))
    }
}

/// Compiles every module's declarations, `(module id, declaration)`.
///
/// # Errors
///
/// Every [`SchemaError`] found; the server refuses to start on any.
pub fn compile<'a>(
    declarations: impl IntoIterator<Item = (&'a str, &'a AuthzTypeDef)>,
) -> Result<CompiledSchema, Vec<SchemaError>> {
    let mut errors = Vec::new();
    let mut types = BTreeMap::new();
    for (module, def) in declarations {
        let error = |type_name: &str, message: String| SchemaError {
            module: module.to_owned(),
            type_name: type_name.to_owned(),
            message,
        };
        if def.name.contains('/') {
            errors.push(error(
                &def.name,
                format!("a module declares types only in its own namespace `{module}/…`"),
            ));
            continue;
        }
        let name = format!("{module}/{}", def.name);
        if !is_valid_type_name(&def.name) {
            errors.push(error(
                &name,
                "a type name must match `[a-z][a-z0-9-]*` (at most 32 characters)".to_owned(),
            ));
            continue;
        }
        types.insert(
            name.clone(),
            CompiledType {
                name,
                module: module.to_owned(),
                def: def.clone(),
            },
        );
    }
    if errors.is_empty() {
        Ok(CompiledSchema { types })
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::SubjectType as S;

    use super::*;

    fn folder() -> AuthzTypeDef {
        AuthzTypeDef::new("folder")
            .relation("owner", [S::ACCOUNT])
            .permission("view", ["owner"])
            .visibility("view")
    }

    #[test]
    fn module_type_is_namespaced() {
        let def = folder();

        let schema = compile([("files", &def)]).unwrap();

        let folder = schema.get("files/folder").unwrap();
        assert_eq!((folder.name(), folder.module()), ("files/folder", "files"));
        assert!(folder.permission("view").is_some());
        assert!(schema.get("folder").is_none());
        let id: stube_sdk::ObjectRef = "stube:files:folder:01890a5d-ac96-774b-bcce-b302099a8057"
            .parse()
            .unwrap();
        assert!(schema.get(&id.type_name).is_some());
    }

    #[test]
    fn module_cannot_declare_core_type() {
        let def = AuthzTypeDef::new("core/household")
            .relation("owner", [S::ACCOUNT])
            .permission("view", ["owner"])
            .visibility("view");

        let errors = compile([("files", &def)]).unwrap_err();

        assert_eq!(errors.len(), 1);
        let message = errors[0].to_string();
        assert!(
            message.contains("`files`") && message.contains("`core/household`"),
            "{message}"
        );
    }
}
