//! The tool catalog (mcp-host design D2, D3 and D12): the immutable list of contributed
//! tools, sorted by name, and the per-household gate that decides what one request sees.
//!
//! A tool is visible when its module is on for the household, the request's approval
//! snapshot names it, and the token holds its scopes. A `<module>:write` scope satisfies
//! `<module>:read`. The gate hides items rather than refusing them, so a disabled
//! module's tool is unknown to the client, as design D12 requires.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::mcp::ToolSpec;
use stube_sdk::principal::Scopes;
use stube_sdk::{HouseholdId, Problem};

/// How long a client may cache a list result (design D3, SEP-2549).
pub const TTL_MS: u64 = 300_000;

/// One contributed tool.
#[derive(Debug, Clone)]
pub struct Entry {
    name: String,
    scopes: Vec<String>,
    tool: Option<ToolSpec>,
    input: Option<jsonschema::Validator>,
    output: Option<jsonschema::Validator>,
}

impl Entry {
    /// The tool's full name, `<module>_<action>`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The module that owns it, from the name's prefix.
    #[must_use]
    pub fn owner(&self) -> &str {
        self.name
            .split_once('_')
            .map_or(self.name.as_str(), |(module, _)| module)
    }

    /// The scopes a call requires.
    #[must_use]
    pub fn scopes(&self) -> &[String] {
        &self.scopes
    }

    /// What a call of this tool runs with: the `held` scopes and the ones the tool declares
    /// that they satisfy. Modules check scopes exactly, so without this a tool listed for
    /// `<module>:write` would refuse its own call. Reads the tool does not declare stay out.
    #[must_use]
    pub fn call_scopes(&self, held: &Scopes) -> Scopes {
        held.iter()
            .chain(
                self.scopes
                    .iter()
                    .map(String::as_str)
                    .filter(|scope| satisfies(held, scope)),
            )
            .collect()
    }

    /// The contribution, when the entry came from one.
    #[must_use]
    pub fn tool(&self) -> Option<&ToolSpec> {
        self.tool.as_ref()
    }

    /// The compiled validator of the tool's input schema, when it came from one.
    pub(crate) fn input(&self) -> Option<&jsonschema::Validator> {
        self.input.as_ref()
    }

    /// The compiled validator of the tool's output schema, when it came from one.
    pub(crate) fn output(&self) -> Option<&jsonschema::Validator> {
        self.output.as_ref()
    }

    /// Whether this request may see the tool.
    #[must_use]
    pub fn visible(&self, view: &View) -> bool {
        let enabled = self.owner() == stube_sdk::CORE_ID || view.enabled.contains(self.owner());
        enabled
            && view.snapshot.iter().any(|name| name == &self.name)
            && self
                .scopes
                .iter()
                .all(|scope| satisfies(&view.scopes, scope))
    }
}

/// Whether `scopes` grant `required`, with `<module>:write` satisfying `<module>:read`.
/// The one rule for the consent page, the tool list and the call: it never crosses modules
/// and no admin scope takes part in it.
#[must_use]
pub fn satisfies(scopes: &Scopes, required: &str) -> bool {
    if scopes.has(required) {
        return true;
    }
    match required.strip_suffix(":read") {
        Some(owner) => scopes.has(&format!("{owner}:write")),
        None => false,
    }
}

/// What one request may see: its scopes, its household's modules and its approval.
#[derive(Debug, Clone)]
pub struct View {
    /// The token's scopes.
    pub scopes: Scopes,
    /// The modules on for the household.
    pub enabled: BTreeSet<String>,
    /// The tools the approval's snapshot names.
    pub snapshot: Vec<String>,
}

impl View {
    /// The view of one request.
    #[must_use]
    pub fn new(scopes: Scopes, enabled: BTreeSet<String>, snapshot: Vec<String>) -> Self {
        Self {
            scopes,
            enabled,
            snapshot,
        }
    }
}

/// Every contributed tool, by full name, sorted.
#[derive(Debug, Default, Clone)]
pub struct Catalog {
    entries: BTreeMap<String, Entry>,
    resources: BTreeSet<String>,
}

impl Catalog {
    /// The catalog of `tools`, each named `<module>_<action>`.
    #[must_use]
    pub fn new(tools: impl IntoIterator<Item = (String, ToolSpec)>) -> Self {
        let entries = tools
            .into_iter()
            .map(|(name, tool)| {
                let scopes = tool.required_scopes(
                    name.split_once('_')
                        .map_or(name.as_str(), |(module, _)| module),
                );
                let entry = Entry {
                    name: name.clone(),
                    input: jsonschema::validator_for(&tool.input_schema).ok(),
                    output: jsonschema::validator_for(&tool.output_schema).ok(),
                    scopes,
                    tool: Some(tool),
                };
                (name, entry)
            })
            .collect();
        Self {
            entries,
            resources: BTreeSet::new(),
        }
    }

    /// Register the module types whose content is covered by the module's read tool.
    #[must_use]
    pub fn with_resources<'a>(
        mut self,
        resources: impl IntoIterator<Item = (&'static str, &'a stube_sdk::mcp::ResourceSpec)>,
    ) -> Self {
        self.resources = resources
            .into_iter()
            .map(|(owner, spec)| format!("{owner}/{}", spec.type_name))
            .collect();
        self
    }

    pub(crate) fn resource(&self, id: &stube_sdk::GlobalId) -> Option<&Entry> {
        if !self
            .resources
            .contains(&format!("{}/{}", id.module(), id.type_name()))
        {
            return None;
        }
        let entry = self.entry(&format!("{}_read", id.module()))?;
        entry.tool()?.annotations.read_only.then_some(entry)
    }

    /// A catalog that only records scopes, for the header gate's tests.
    #[cfg(test)]
    pub(crate) fn with_scopes(scopes: impl IntoIterator<Item = (String, Vec<String>)>) -> Self {
        let entries = scopes
            .into_iter()
            .map(|(name, scopes)| {
                let entry = Entry {
                    name: name.clone(),
                    scopes,
                    tool: None,
                    input: None,
                    output: None,
                };
                (name, entry)
            })
            .collect();
        Self {
            entries,
            resources: BTreeSet::new(),
        }
    }

    /// Every entry, sorted by name.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// The entry `name`, whether or not this request may see it.
    #[must_use]
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.get(name)
    }

    /// The tools `view` may see, in ascending name order.
    pub fn list<'a>(&'a self, view: &'a View) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries
            .values()
            .filter(move |entry| entry.visible(view))
    }

    /// The tool `name` if `view` may see it; an unknown or hidden tool is `None`.
    #[must_use]
    pub fn resolve<'a>(&'a self, name: &str, view: &View) -> Option<&'a Entry> {
        self.entries.get(name).filter(|entry| entry.visible(view))
    }
}

/// The per-household module choices from core-foundation's [`HouseholdModules`] source
/// (design D12). The source caches each household's set for 5 s and drops it on commit in
/// the writing process, so this layer keeps no copy of its own.
pub struct Enablement {
    source: Arc<dyn HouseholdModules>,
}

impl std::fmt::Debug for Enablement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enablement").finish_non_exhaustive()
    }
}

impl Enablement {
    /// The choices of `source`.
    #[must_use]
    pub fn new(source: Arc<dyn HouseholdModules>) -> Self {
        Self { source }
    }

    /// The modules on for `household`.
    ///
    /// # Errors
    ///
    /// What the store failed with.
    pub async fn enabled(&self, household: HouseholdId) -> Result<BTreeSet<String>, Problem> {
        self.source.enabled_set(household).await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::Mutex;

    use stube_sdk::BoxFuture;
    use stube_sdk::mcp::ToolAnnotations;

    use super::*;

    fn tool(action: &str, read_only: bool) -> ToolSpec {
        ToolSpec::builder(action, "Title", "Does a thing")
            .input_schema(serde_json::json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            }))
            .output_schema(serde_json::json!({"type": "object"}))
            .annotations(ToolAnnotations::new(read_only, false, read_only, false))
            .build()
            .unwrap()
    }

    fn catalog() -> Catalog {
        Catalog::new([
            ("files_delete".to_owned(), tool("delete", false)),
            ("demo_get".to_owned(), tool("get", true)),
            ("core_whoami".to_owned(), tool("whoami", true)),
            ("demo_create".to_owned(), tool("create", false)),
        ])
    }

    fn view(scopes: &[&str], enabled: &[&str], snapshot: &[&str]) -> View {
        View::new(
            scopes.iter().map(|scope| (*scope).to_owned()).collect(),
            enabled.iter().map(|module| (*module).to_owned()).collect(),
            snapshot.iter().map(|name| (*name).to_owned()).collect(),
        )
    }

    fn all() -> View {
        view(
            &["demo:read", "demo:write", "files:write", "core:read"],
            &["demo", "files"],
            &["demo_get", "demo_create", "files_delete", "core_whoami"],
        )
    }

    fn names(view: &View) -> Vec<String> {
        catalog()
            .list(view)
            .map(|entry| entry.name().to_owned())
            .collect()
    }

    #[test]
    fn tools_list_is_sorted_and_stable() {
        let view = all();

        let first = names(&view);
        let second = names(&view);

        assert_eq!(
            first,
            ["core_whoami", "demo_create", "demo_get", "files_delete"]
        );
        assert_eq!(first, second);
        assert_eq!(TTL_MS, 300_000);
    }

    #[test]
    fn tools_list_is_filtered_by_scope() {
        let view = view(&["demo:read"], &["demo"], &["demo_get", "demo_create"]);

        assert_eq!(names(&view), ["demo_get"]);
    }

    #[test]
    fn write_scope_implies_read() {
        let view = view(&["demo:write"], &["demo"], &["demo_get", "demo_create"]);

        assert_eq!(names(&view), ["demo_create", "demo_get"]);
    }

    #[test]
    fn only_write_satisfies_read_and_only_in_its_area() {
        let scopes = |held: &[&str]| held.iter().copied().collect::<Scopes>();

        assert!(satisfies(&scopes(&["files:write"]), "files:read"));
        for (held, required) in [
            ("files:write", "photos:read"),
            ("files:write", "core:read"),
            ("files:read", "files:write"),
            ("core:write", "core:admin"),
            ("core:admin", "core:read"),
            ("core:admin", "core:write"),
            ("instance:admin", "core:read"),
            ("instance:admin", "files:read"),
            ("core:write", "instance:admin"),
        ] {
            assert!(
                !satisfies(&scopes(&[held]), required),
                "{held} -> {required}"
            );
        }
    }

    #[test]
    fn a_tool_outside_an_older_snapshot_stays_hidden() {
        let view = view(&["demo:write"], &["demo"], &["demo_create"]);

        assert_eq!(names(&view), ["demo_create"]);
        assert!(catalog().resolve("demo_get", &view).is_none());
    }

    #[test]
    fn disabled_module_is_hidden_and_unknown() {
        let view = view(
            &["demo:read", "demo:write"],
            &["files"],
            &["demo_get", "demo_create"],
        );
        let catalog = catalog();

        assert!(catalog.list(&view).next().is_none());
        assert!(catalog.resolve("demo_get", &view).is_none());
        // The same tool is known and visible when the module is on.
        assert!(catalog.entry("demo_get").is_some());
        assert!(catalog.resolve("demo_get", &all()).is_some());
    }

    /// Modules on for one household only, counting the store's lookups.
    struct Choices {
        households: Mutex<HashMap<HouseholdId, BTreeSet<String>>>,
        lookups: Mutex<usize>,
    }

    impl HouseholdModules for Choices {
        fn is_enabled<'a>(
            &'a self,
            household: HouseholdId,
            module: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            let enabled = self
                .households
                .lock()
                .unwrap()
                .get(&household)
                .is_some_and(|modules| modules.contains(module));
            Box::pin(async move { Ok(enabled) })
        }

        fn enabled_set(
            &self,
            household: HouseholdId,
        ) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
            *self.lookups.lock().unwrap() += 1;
            let enabled = self
                .households
                .lock()
                .unwrap()
                .get(&household)
                .cloned()
                .unwrap_or_default();
            Box::pin(async move { Ok(enabled) })
        }
    }

    #[tokio::test]
    async fn other_household_unaffected() {
        let home = HouseholdId::new();
        let other = HouseholdId::new();
        let source = Arc::new(Choices {
            households: Mutex::new(HashMap::from([
                (home, BTreeSet::from(["demo".to_owned()])),
                (other, BTreeSet::new()),
            ])),
            lookups: Mutex::new(0),
        });
        let enablement = Enablement::new(source.clone());

        assert_eq!(
            enablement.enabled(home).await.unwrap(),
            BTreeSet::from(["demo".to_owned()])
        );
        assert!(enablement.enabled(other).await.unwrap().is_empty());
        // No cache here: each read asks the source, so a source change is visible at once
        // without crossing households.
        source
            .households
            .lock()
            .unwrap()
            .insert(home, BTreeSet::new());
        source
            .households
            .lock()
            .unwrap()
            .insert(other, BTreeSet::from(["demo".to_owned()]));
        assert!(enablement.enabled(home).await.unwrap().is_empty());
        assert_eq!(
            enablement.enabled(other).await.unwrap(),
            BTreeSet::from(["demo".to_owned()])
        );
        assert_eq!(*source.lookups.lock().unwrap(), 4);
    }
}
