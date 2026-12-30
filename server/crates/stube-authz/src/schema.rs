//! The compiled schema (design D2): every declared object type, namespaced by the
//! contributing module, validated once at startup.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::builtins::HOUSEHOLD_ROLES;
use stube_sdk::authz::{
    AuthzTypeDef, PermissionDef, RelationDef, SubjectType, Term, is_valid_name, is_valid_type_name,
};

/// The household type; `household:<permission>` terms name its permissions.
pub const HOUSEHOLD: &str = "core/household";

/// One problem with one module's declaration; startup reports all of them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("module `{module}`, authz type `{type_name}`: {message}")]
pub struct SchemaError {
    /// The contributing module.
    pub module: &'static str,
    /// The type as declared (`<module>/<name>` when the name is valid).
    pub type_name: String,
    /// What is wrong.
    pub message: String,
}

/// A declared object type, registered as `<module>/<name>`.
#[derive(Debug, Clone)]
pub struct CompiledType {
    name: String,
    module: &'static str,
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
    pub const fn module(&self) -> &'static str {
        self.module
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

    /// Whether `relation` is a virtual household role, read from memberships (D3).
    #[must_use]
    pub fn is_virtual(&self, relation: &str) -> bool {
        self.name == HOUSEHOLD && HOUSEHOLD_ROLES.contains(&relation)
    }

    /// Whether tuples may name `relation`: a declared, non-virtual relation.
    #[must_use]
    pub fn is_writable(&self, relation: &str) -> bool {
        self.relation(relation).is_some() && !self.is_virtual(relation)
    }
}

/// A relation of a type: `(type, relation)`.
type Edge = (String, String);

/// Every declared object type, by full name, with the closures compiled from it.
#[derive(Debug, Clone, Default)]
pub struct CompiledSchema {
    types: BTreeMap<String, CompiledType>,
    /// Per type, its relations whose tuples can change some type's visibility (D16).
    visibility: BTreeMap<String, BTreeSet<String>>,
    /// Per object type, the types whose permissions read its tuples (D7).
    dependents: BTreeMap<String, Vec<String>>,
}

impl CompiledSchema {
    /// Whether writing or removing a `type_name#relation` tuple can change any type's
    /// visibility, so it moves the ACL epoch (D16). Relations a type declares
    /// [`structural`](AuthzTypeDef::structural_relation) never do: they only place the
    /// object they belong to, which the module's change log reports.
    #[must_use]
    pub fn affects_visibility(&self, type_name: &str, relation: &str) -> bool {
        self.visibility
            .get(type_name)
            .is_some_and(|relations| relations.contains(relation))
    }

    /// The visibility closure as parallel `(object types, relations)` arrays, for the
    /// expiry probe (D16).
    #[must_use]
    pub fn visibility_pairs(&self) -> (Vec<String>, Vec<String>) {
        self.visibility
            .iter()
            .flat_map(|(ty, relations)| relations.iter().map(move |r| (ty.clone(), r.clone())))
            .unzip()
    }

    /// The types whose listings a write of an `object_type` tuple can change, so
    /// their type revisions move (D7).
    #[must_use]
    pub fn dependents_of(&self, object_type: &str) -> &[String] {
        self.dependents.get(object_type).map_or(&[], Vec::as_slice)
    }

    /// Adds to `relations` every relation `name` on `type_name` reads, directly or
    /// through other permissions, arrows and nested groups; `seen` guards cycles.
    fn closure(
        &self,
        type_name: &str,
        name: &str,
        seen: &mut BTreeSet<Edge>,
        relations: &mut BTreeSet<Edge>,
    ) {
        // Virtual household roles come from memberships, never from tuples.
        let Some(ty) = self.get(type_name).filter(|ty| !ty.is_virtual(name)) else {
            return;
        };
        if !seen.insert((type_name.to_owned(), name.to_owned())) {
            return;
        }
        if let Some(relation) = ty.relation(name) {
            relations.insert((type_name.to_owned(), name.to_owned()));
            let group = SubjectType::GROUP_MEMBERS;
            if relation.allowed.contains(&group) {
                let member = group.relation.as_deref().unwrap_or_default();
                self.closure(&group.type_name, member, seen, relations);
            }
        } else if let Some(permission) = ty.permission(name) {
            for term in &permission.union {
                match term {
                    Term::Ref(next) => self.closure(type_name, next, seen, relations),
                    Term::Arrow { tupleset, computed } => {
                        self.closure(type_name, tupleset, seen, relations);
                        let targets = ty.relation(tupleset).map(|r| r.allowed.as_slice());
                        for target in targets.unwrap_or_default() {
                            self.closure(&target.type_name, computed, seen, relations);
                        }
                    }
                    // Household terms read memberships, which bump on their own.
                    _ => {}
                }
            }
        }
    }

    fn compile_closures(&mut self) {
        let mut visibility = BTreeSet::new();
        let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for ty in self.types.values() {
            if ty.def.permissions.is_empty() {
                continue;
            }
            self.closure(
                &ty.name,
                &ty.def.visibility,
                &mut BTreeSet::new(),
                &mut visibility,
            );
            let (mut seen, mut reads) = (BTreeSet::new(), BTreeSet::new());
            for permission in &ty.def.permissions {
                self.closure(&ty.name, &permission.name, &mut seen, &mut reads);
            }
            let read_types: BTreeSet<String> = reads.into_iter().map(|(t, _)| t).collect();
            for read in read_types {
                dependents.entry(read).or_default().push(ty.name.clone());
            }
        }
        for (ty, relation) in visibility {
            self.visibility.entry(ty).or_default().insert(relation);
        }
        // A structural relation evidences where an object lives, not a grant: writing it
        // changes only that object, which the module's change log reports, so it must not
        // reset every sync state of the household (D16).
        for ty in self.types.values() {
            for relation in &ty.def.structural_relations {
                if let Some(relations) = self.visibility.get_mut(&ty.name) {
                    relations.remove(relation);
                }
            }
        }
        self.dependents = dependents;
    }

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
    declarations: impl IntoIterator<Item = (&'static str, &'a AuthzTypeDef)>,
) -> Result<CompiledSchema, Vec<SchemaError>> {
    let mut errors = Vec::new();
    let mut types = BTreeMap::new();
    for (module, def) in declarations {
        let error = |type_name: &str, message: String| SchemaError {
            module,
            type_name: type_name.to_owned(),
            message,
        };
        let name = format!("{module}/{}", def.name);
        let shown = if def.name.contains('/') {
            &def.name
        } else {
            &name
        };
        for term in &def.errors {
            errors.push(error(shown, term.to_string()));
        }
        if def.name.contains('/') {
            errors.push(error(
                shown,
                format!(
                    "a local type name must not contain `/`; module `{module}` declares \
                     `<name>`, registered as `{module}/<name>`"
                ),
            ));
            continue;
        }
        if !is_valid_type_name(&def.name) {
            errors.push(error(
                shown,
                "a type name must match `[a-z][a-z0-9-]*` (at most 32 characters)".to_owned(),
            ));
            continue;
        }
        if types.contains_key(&name) {
            errors.push(error(shown, "the type is declared twice".to_owned()));
            continue;
        }
        types.insert(
            name.clone(),
            CompiledType {
                name,
                module,
                def: def.clone(),
            },
        );
    }
    let mut schema = CompiledSchema {
        types,
        ..CompiledSchema::default()
    };
    for ty in schema.types() {
        let mut report = |message: String| {
            errors.push(SchemaError {
                module: ty.module,
                type_name: ty.name.clone(),
                message,
            });
        };
        validate_type(&schema, ty, &mut report);
    }
    if errors.is_empty() {
        schema.compile_closures();
        Ok(schema)
    } else {
        Err(errors)
    }
}

/// Usersets a relation may accept: group members and the household audiences.
fn is_supported_userset(subject: &SubjectType) -> bool {
    [
        SubjectType::GROUP_MEMBERS,
        SubjectType::HOUSEHOLD_VIEW,
        SubjectType::HOUSEHOLD_EDIT,
    ]
    .contains(subject)
}

/// Every rule of design D2 that concerns one type, reported through `report`.
fn validate_type(schema: &CompiledSchema, ty: &CompiledType, report: &mut impl FnMut(String)) {
    let def = &ty.def;
    let mut names = BTreeSet::new();
    let relation_names = def.relations.iter().map(|r| r.name.as_str());
    let permission_names = def.permissions.iter().map(|p| p.name.as_str());
    for name in relation_names.chain(permission_names) {
        if !is_valid_name(name) {
            report(format!("name `{name}` must match `[a-z][a-z0-9_]*`"));
        }
        if !names.insert(name) {
            report(format!(
                "`{name}` is declared more than once (relations and permissions share one namespace)"
            ));
        }
    }

    for relation in &def.relations {
        for subject in &relation.allowed {
            if schema.get(&subject.type_name).is_none() {
                report(format!(
                    "relation `{}` accepts unknown type `{}`",
                    relation.name, subject.type_name
                ));
            }
            if subject.relation.is_some() && !is_supported_userset(subject) {
                report(format!(
                    "relation `{}` accepts userset `{subject}`; only `core/group#member`, \
                     `core/household#view` and `core/household#edit` are supported",
                    relation.name
                ));
            }
        }
    }

    for members_only in &def.members_only_relations {
        let Some(relation) = def.find_relation(members_only) else {
            report(format!(
                "members-only relation `{members_only}` is not a declared relation"
            ));
            continue;
        };
        // Only a guest's account tuple is ignored, not what a set of theirs holds.
        if relation
            .allowed
            .iter()
            .any(|s| *s == SubjectType::HOUSEHOLD_VIEW || *s == SubjectType::GROUP_MEMBERS)
        {
            report(format!(
                "members-only relation `{members_only}` accepts a subject guests are part of"
            ));
        }
    }

    for structural in &def.structural_relations {
        if def.find_relation(structural).is_none() {
            report(format!(
                "structural relation `{structural}` is not a declared relation"
            ));
        } else if def
            .share_roles
            .iter()
            .any(|role| &role.relation == structural)
        {
            report(format!(
                "relation `{structural}` cannot be structural and a share role: a share grants \
                 access, so it must move the epoch"
            ));
        }
    }

    for permission in &def.permissions {
        for term in &permission.union {
            validate_term(schema, ty, permission, term, report);
        }
    }

    if let Some(cycle) = computed_cycle(def, ty.name == HOUSEHOLD) {
        report(format!(
            "computed usersets form a cycle: {}",
            cycle
                .iter()
                .map(|p| format!("`{p}`"))
                .collect::<Vec<_>>()
                .join(" -> ")
        ));
    }

    // Only the core's subject-only types (`core/account`, `core/link`) may declare
    // no visibility.
    let subject_only = ty.module == stube_sdk::CORE_ID && def.permissions.is_empty();
    if !subject_only && def.find_permission(&def.visibility).is_none() {
        report(format!(
            "visibility `{}` is not a permission of the type",
            def.visibility
        ));
    }

    validate_share_roles(def, report);
}

fn validate_term(
    schema: &CompiledSchema,
    ty: &CompiledType,
    permission: &PermissionDef,
    term: &Term,
    report: &mut impl FnMut(String),
) {
    let def = &ty.def;
    let p = &permission.name;
    match term {
        Term::Ref(name) => {
            if def.find_relation(name).is_none() && def.find_permission(name).is_none() {
                report(format!("permission `{p}` refers to unknown `{name}`"));
            }
        }
        Term::Arrow { tupleset, computed } => {
            let Some(relation) = def.find_relation(tupleset) else {
                let what = if def.find_permission(tupleset).is_some() {
                    "a permission, not a relation"
                } else {
                    "not declared"
                };
                report(format!(
                    "permission `{p}` uses arrow `{tupleset}->{computed}`, but `{tupleset}` is {what}"
                ));
                return;
            };
            for subject in &relation.allowed {
                let Some(target) = schema.get(&subject.type_name) else {
                    continue; // reported as an unknown type
                };
                if target.relation(computed).is_none() && target.permission(computed).is_none() {
                    report(format!(
                        "permission `{p}` uses arrow `{tupleset}->{computed}`, but `{}` has no `{computed}`",
                        subject.type_name
                    ));
                }
            }
        }
        Term::Household(name) => {
            let declared = schema
                .get(HOUSEHOLD)
                .is_some_and(|household| household.permission(name).is_some());
            if !declared {
                report(format!(
                    "permission `{p}` names unknown household permission `household:{name}`"
                ));
            }
        }
        _ => report(format!(
            "permission `{p}` uses an unsupported term `{term}`"
        )),
    }
}

/// A cycle of permissions referring to each other through `Ref` terms (and, on the
/// household itself, `household:` terms), if any.
fn computed_cycle(def: &AuthzTypeDef, household: bool) -> Option<Vec<String>> {
    fn visit<'a>(
        def: &'a AuthzTypeDef,
        household: bool,
        name: &'a str,
        path: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> Option<Vec<String>> {
        if let Some(start) = path.iter().position(|p| *p == name) {
            let mut cycle: Vec<String> = path[start..].iter().map(|p| (*p).to_owned()).collect();
            cycle.push(name.to_owned());
            return Some(cycle);
        }
        if !done.insert(name) {
            return None;
        }
        let permission = def.find_permission(name)?;
        path.push(name);
        for term in &permission.union {
            let next = match term {
                Term::Ref(next) => next,
                Term::Household(next) if household => next,
                _ => continue,
            };
            if def.find_permission(next).is_some()
                && let Some(cycle) = visit(def, household, next, path, done)
            {
                return Some(cycle);
            }
        }
        path.pop();
        None
    }
    let mut done = BTreeSet::new();
    def.permissions
        .iter()
        .find_map(|p| visit(def, household, &p.name, &mut Vec::new(), &mut done))
}

fn validate_share_roles(def: &AuthzTypeDef, report: &mut impl FnMut(String)) {
    if def.share_roles.is_empty() {
        return;
    }
    if def.find_permission("share").is_none() {
        report("share roles need a `share` permission".to_owned());
    }
    if def.find_permission("edit").is_none() && def.find_permission("view").is_none() {
        report("share roles need an `edit` or `view` permission".to_owned());
    }
    for role in &def.share_roles {
        match def.find_relation(&role.relation) {
            None => report(format!(
                "share role `{}` is not a relation of the type",
                role.relation
            )),
            Some(relation) if role.implies == "submit" || role.link_only => {
                if relation.allowed != [SubjectType::LINK] {
                    let kind = if role.link_only { "link" } else { "submission" };
                    report(format!(
                        "{kind} role `{}` must accept only links",
                        role.relation
                    ));
                }
            }
            Some(relation) => {
                // A members-only relation names who it takes; the others are refused when
                // shared with.
                let required: &[SubjectType] =
                    if def.members_only_relations.contains(&role.relation) {
                        &[SubjectType::ACCOUNT]
                    } else {
                        &SubjectType::SHAREES
                    };
                if let Some(missing) = required
                    .iter()
                    .find(|sharee| !relation.allowed.contains(sharee))
                {
                    report(format!(
                        "share role `{}` must accept every sharee, but not `{missing}`",
                        role.relation
                    ));
                }
            }
        }
        if def.find_permission(&role.implies).is_none() {
            report(format!(
                "share role `{}` implies `{}`, which is not a permission",
                role.relation, role.implies
            ));
            continue;
        }
        // No escalation: a sharer needs `implies`, so every permission the role's
        // relation grants on this object must follow from `implies`.
        for permission in &def.permissions {
            let reached = ref_closure(def, &permission.name);
            if reached.contains(role.relation.as_str())
                && permission.name != role.implies
                && !reached.contains(role.implies.as_str())
            {
                report(format!(
                    "share role `{}` grants `{}`, which `{}` does not imply",
                    role.relation, permission.name, role.implies
                ));
            }
        }
    }
}

/// Every relation and permission `name` reaches through `Ref` terms on the same type.
fn ref_closure<'a>(def: &'a AuthzTypeDef, name: &'a str) -> BTreeSet<&'a str> {
    let mut reached = BTreeSet::new();
    let mut stack = vec![name];
    while let Some(next) = stack.pop() {
        if !reached.insert(next) {
            continue;
        }
        if let Some(permission) = def.find_permission(next) {
            stack.extend(permission.union.iter().filter_map(|term| match term {
                Term::Ref(r) => Some(r.as_str()),
                _ => None,
            }));
        }
    }
    reached
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::SubjectType as S;

    use super::*;

    fn core() -> Vec<AuthzTypeDef> {
        crate::builtins::builtins()
    }

    fn compile_with(
        module: &'static str,
        defs: &[AuthzTypeDef],
    ) -> Result<CompiledSchema, Vec<SchemaError>> {
        let core = core();
        compile(
            core.iter()
                .map(|d| (stube_sdk::CORE_ID, d))
                .chain(defs.iter().map(|d| (module, d))),
        )
    }

    /// The single error compiling `def` in module `files`.
    fn single_error(def: AuthzTypeDef) -> String {
        let errors = compile_with("files", &[def]).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:#?}");
        errors[0].to_string()
    }

    fn folder() -> AuthzTypeDef {
        AuthzTypeDef::new("folder")
            .relation("parent", [S::type_("files/folder")])
            .structural_relation("parent")
            .relation("owner", [S::ACCOUNT])
            .relation("editor", S::SHAREES)
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("edit", ["owner", "editor", "parent->edit"])
            .permission("view", ["viewer", "edit", "parent->view"])
            .permission("share", ["owner", "parent->share", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit")
    }

    #[test]
    fn builtins_compile() {
        let schema = compile_with("files", &[]).unwrap();

        let names: Vec<&str> = schema.types().map(CompiledType::name).collect();
        assert_eq!(
            names,
            ["core/account", "core/group", "core/household", "core/link"]
        );
        let account = schema.get("core/account").unwrap();
        assert!(account.def().relations.is_empty() && account.def().permissions.is_empty());
        let group = schema.get("core/group").unwrap();
        assert_eq!(
            group.permission("manage").unwrap().union,
            [
                Term::Ref("manager".into()),
                Term::Household("manage".into())
            ]
        );
    }

    #[test]
    fn household_permission_table_matches_roles() {
        let schema = compile_with("files", &[]).unwrap();
        let household = schema.get(HOUSEHOLD).unwrap();
        let roles = |p: &str| -> Vec<String> {
            household
                .permission(p)
                .unwrap()
                .union
                .iter()
                .map(ToString::to_string)
                .collect()
        };

        let all = ["owner", "admin", "member", "guest"];
        assert_eq!(roles("view"), all);
        assert_eq!(roles("view_members"), all);
        assert_eq!(roles("edit"), ["owner", "admin", "member"]);
        for p in [
            "manage",
            "manage_members",
            "manage_join_rules",
            "manage_service_accounts",
            "manage_groups",
            "view_audit",
        ] {
            assert_eq!(roles(p), ["owner", "admin"], "{p}");
        }
        for p in ["own", "manage_owners", "delete"] {
            assert_eq!(roles(p), ["owner"], "{p}");
        }
        assert_eq!(household.def().permissions.len(), 12);
        assert_eq!(household.def().visibility, "view");
    }

    #[test]
    fn household_role_relations_are_not_writable() {
        let schema = compile_with("files", &[folder()]).unwrap();
        let household = schema.get(HOUSEHOLD).unwrap();

        for role in ["owner", "admin", "member", "guest"] {
            assert!(household.is_virtual(role), "{role}");
            assert!(!household.is_writable(role), "{role}");
        }
        assert!(!household.is_writable("view"));
        assert!(schema.get("core/group").unwrap().is_writable("member"));
        let folder = schema.get("files/folder").unwrap();
        assert!(folder.is_writable("viewer") && !folder.is_virtual("owner"));
        assert!(!folder.is_writable("view"));
    }

    #[test]
    fn structural_relation_must_be_declared() {
        let message = single_error(
            AuthzTypeDef::new("note")
                .relation("child", [S::type_("files/note")])
                .structural_relation("parent")
                .permission("view", ["child->view"])
                .visibility("view"),
        );

        assert!(
            message.contains("structural relation `parent` is not a declared relation"),
            "{message}"
        );
    }

    #[test]
    fn structural_relation_cannot_be_a_share_role() {
        let message = single_error(
            AuthzTypeDef::new("note")
                .relation("child", [S::type_("files/note")])
                .relation("viewer", S::SHAREES)
                .structural_relation("viewer")
                .permission("view", ["child->view", "viewer"])
                .permission("share", ["child->share"])
                .visibility("view")
                .share_role("viewer", "view"),
        );

        assert!(
            message.contains("cannot be structural and a share role"),
            "{message}"
        );
    }

    #[test]
    fn visibility_closure_skips_structural_relations() {
        let notes = AuthzTypeDef::new("note")
            .relation("folder", [S::type_("files/folder")])
            .relation("commenter", [S::ACCOUNT])
            .permission("view", ["folder->view"])
            .permission("comment", ["commenter"])
            .visibility("view");

        let schema = compile_with("files", &[folder(), notes]).unwrap();

        // `parent` only places a node; grants on the node still move the epoch.
        assert!(!schema.affects_visibility("files/folder", "parent"));
        for relation in ["viewer", "editor", "owner"] {
            assert!(
                schema.affects_visibility("files/folder", relation),
                "{relation}"
            );
        }
        assert!(schema.affects_visibility("files/note", "folder"));
        assert!(schema.affects_visibility("core/group", "member"));
        for role in ["owner", "admin", "member", "guest"] {
            assert!(!schema.affects_visibility(HOUSEHOLD, role), "{role}");
        }
        assert_eq!(schema.dependents_of(HOUSEHOLD).len(), 0);
        assert!(!schema.affects_visibility("files/note", "commenter"));
        // A group's own visibility reads its managers.
        assert!(schema.affects_visibility("core/group", "manager"));
        let (types, relations) = schema.visibility_pairs();
        assert!(
            !types
                .iter()
                .zip(&relations)
                .any(|(t, r)| t == "files/note" && r == "commenter")
        );

        assert_eq!(
            schema.dependents_of("files/folder"),
            ["files/folder", "files/note"]
        );
        let of_group = schema.dependents_of("core/group");
        assert!(
            of_group.iter().any(|t| t == "files/folder")
                && of_group.iter().any(|t| t == "core/group")
        );
        assert_eq!(schema.dependents_of("files/note").len(), 1);
    }

    #[test]
    fn design_folder_compiles() {
        assert!(compile_with("files", &[folder()]).is_ok());
    }

    #[test]
    fn rejects_arrow_through_permission() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .permission("parent", ["owner"])
                .permission("view", ["owner", "parent->view"])
                .visibility("view"),
        );
        assert!(
            message.contains("files/folder")
                && message.contains("`view`")
                && message.contains("`parent` is a permission"),
            "{message}"
        );
    }

    #[test]
    fn rejects_computed_cycle() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["owner", "edit"])
                .permission("edit", ["view"])
                .visibility("view"),
        );
        assert!(
            message.contains("cycle") && message.contains("`view`") && message.contains("`edit`"),
            "{message}"
        );
    }

    #[test]
    fn rejects_relation_permission_name_clash() {
        let clash = AuthzTypeDef::new("folder")
            .relation("view", [S::ACCOUNT])
            .relation("owner", [S::ACCOUNT])
            .permission("view", ["owner"])
            .visibility("view");
        let message = single_error(clash);
        assert!(
            message.contains("`view` is declared more than once"),
            "{message}"
        );
    }

    #[test]
    fn rejects_unknown_ref() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["owner", "viewer"])
                .visibility("view"),
        );
        assert!(message.contains("unknown `viewer`"), "{message}");

        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("parent", [S::type_("files/missing")])
                .permission("view", ["parent"])
                .visibility("view"),
        );
        assert!(
            message.contains("unknown type `files/missing`"),
            "{message}"
        );

        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["owner"])
                .visibility("see"),
        );
        assert!(message.contains("visibility `see`"), "{message}");
    }

    #[test]
    fn rejects_share_roles_without_share_permission() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("viewer", S::SHAREES)
                .permission("view", ["viewer"])
                .visibility("view")
                .share_role("viewer", "view"),
        );
        assert!(message.contains("`share` permission"), "{message}");

        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("viewer", [S::ACCOUNT])
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["viewer"])
                .permission("share", ["owner"])
                .visibility("view")
                .share_role("viewer", "view"),
        );
        assert!(message.contains("every sharee"), "{message}");
    }

    #[test]
    fn rejects_members_only_relation_a_guest_reaches_as_part_of_a_set() {
        for subject in [S::HOUSEHOLD_VIEW, S::GROUP_MEMBERS] {
            let message = single_error(
                AuthzTypeDef::new("folder")
                    .relation("viewer", [S::ACCOUNT, subject])
                    .members_only_relation("viewer")
                    .permission("view", ["viewer"])
                    .visibility("view"),
            );
            assert!(message.contains("guests are part of"), "{message}");
        }
    }

    #[test]
    fn rejects_arrow_target_missing_on_subject_type() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .relation("group", [S::type_("core/group")])
                .permission("view", ["owner", "group->share"])
                .visibility("view"),
        );
        assert!(message.contains("`core/group` has no `share`"), "{message}");
    }

    #[test]
    fn rejects_share_role_weaker_than_its_relation() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .relation("editor", S::SHAREES)
                .relation("viewer", S::SHAREES)
                .permission("edit", ["owner", "editor"])
                .permission("view", ["viewer", "edit"])
                .permission("share", ["owner"])
                .visibility("view")
                .share_role("viewer", "view")
                .share_role("editor", "view"),
        );
        assert!(
            message.contains("share role `editor` grants `edit`, which `view` does not imply"),
            "{message}"
        );
    }

    #[test]
    fn module_type_without_visibility_rejected() {
        let message = single_error(AuthzTypeDef::new("thing").relation("owner", [S::ACCOUNT]));
        assert!(message.contains("visibility ``"), "{message}");
    }

    #[test]
    fn household_term_cycle_on_household_rejected() {
        let core = core();
        let mut household = AuthzTypeDef::new("household")
            .relation("member", [])
            .permission("view", ["member"])
            .permission("edit", ["member", "household:manage"])
            .permission("manage", ["household:edit"])
            .visibility("view");
        household.share_roles.clear();
        let others = core.iter().filter(|d| d.name != "household");
        let errors =
            compile(others.chain([&household]).map(|d| (stube_sdk::CORE_ID, d))).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("cycle")),
            "{errors:#?}"
        );
    }

    #[test]
    fn a_link_only_share_role_accepts_links_and_nothing_else() {
        let def = |allowed: &[SubjectType]| {
            AuthzTypeDef::new("print")
                .relation("peeker", allowed.to_vec())
                .permission("view", ["peeker"])
                .permission("share", ["household:manage"])
                .visibility("view")
                .link_share_role("peeker", "view")
        };
        let core = core();
        let good = def(&[S::LINK]);
        compile(
            core.iter()
                .map(|d| (stube_sdk::CORE_ID, d))
                .chain([("files", &good)]),
        )
        .unwrap();
        let message = single_error(def(&S::SHAREES_AND_LINK));
        assert!(message.contains("must accept only links"), "{message}");
    }

    #[test]
    fn rejects_unsupported_userset_subject() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("viewer", [S::userset("files/folder", "viewer")])
                .permission("view", ["viewer"])
                .visibility("view"),
        );
        assert!(
            message.contains("userset `files/folder#viewer`"),
            "{message}"
        );
    }

    #[test]
    fn rejects_household_term_naming_unknown_permission() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .permission("share", ["owner", "household:superadmin"])
                .visibility("share"),
        );
        assert!(message.contains("`household:superadmin`"), "{message}");
    }

    #[test]
    fn rejects_duplicate_type() {
        let errors = compile_with("files", &[folder(), folder()]).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:#?}");
        assert!(errors[0].to_string().contains("declared twice"));
    }

    #[test]
    fn rejects_type_name_that_is_not_a_global_id_segment() {
        for name in ["photo_album", "Album", "a23456789012345678901234567890123"] {
            let def = AuthzTypeDef::new(name)
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["owner"])
                .visibility("view");
            let message = single_error(def);
            assert!(message.contains("`[a-z][a-z0-9-]*`"), "{message}");
        }
    }

    #[test]
    fn invalid_type_name_still_reports_malformed_terms() {
        let def = AuthzTypeDef::new("photo_album")
            .relation("owner", [S::ACCOUNT])
            .permission("view", ["owner", "parent->"])
            .visibility("view");
        let errors = compile_with("photos", &[def]).unwrap_err();
        assert_eq!(errors.len(), 2, "{errors:#?}");
    }

    #[test]
    fn rejects_malformed_term_kept_by_builder() {
        let message = single_error(
            AuthzTypeDef::new("folder")
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["owner", "parent->"])
                .visibility("view"),
        );
        assert!(message.contains("`parent->`"), "{message}");
    }

    #[test]
    fn collects_every_error() {
        let bad = AuthzTypeDef::new("folder")
            .relation("Owner", [S::ACCOUNT])
            .permission("view", ["nobody", "household:root"])
            .visibility("see");
        let errors = compile_with("files", &[bad]).unwrap_err();
        assert_eq!(errors.len(), 4, "{errors:#?}");
    }

    #[test]
    fn module_type_is_namespaced() {
        let schema = compile_with("files", &[folder()]).unwrap();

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

        let errors = compile_with("files", &[def]).unwrap_err();

        assert_eq!(errors.len(), 1);
        let message = errors[0].to_string();
        assert!(
            message.contains("`files`") && message.contains("`core/household`"),
            "{message}"
        );
    }
}
