//! The `/mcp` consent screen (mcp-host design D3 and task 4.3): what is shown, when a
//! grant needs it, and what is recorded when the person agrees.

use std::collections::BTreeMap;
use std::sync::Arc;

use stube_sdk::events::{Events, NewEvent};
use stube_sdk::mcp::{
    ConsentChoice, ConsentExtension, ConsentItem, ConsentRequest, ConsentSection, ToolAnnotations,
};
use stube_sdk::{
    AccountId, BoxFuture, ClientId, GlobalId, HouseholdId, HouseholdTx, Problem, Role,
};

mod texts;

use crate::approvals::{Approvals, Cache};
use crate::catalog::satisfies;
use crate::confirm::{deletes, exposes};

/// The event emitted when an approval is granted.
pub const APPROVAL_CREATED: &str = "dev.stube.core.mcp-approval.created";

/// The name of the choice stored as `unattended_writes`.
const UNATTENDED: &str = "unattended_writes";

/// The words beside that choice; a refused call tells the person to tick them.
pub const UNATTENDED_LABEL: &str = "Let it delete or overwrite without asking me";

/// The unattended choice, quoted as the consent page shows it to a person with `language`.
/// Without one the page follows their browser, so both wordings are named.
pub(crate) fn unattended_choice(language: Option<&str>) -> String {
    let label = |language| texts::of(language).unattended;
    match language {
        Some(language) => format!("\"{}\"", label(language)),
        None => format!(
            "\"{}\" (a German page says \"{}\")",
            label("en"),
            label("de")
        ),
    }
}

/// One tool as the consent screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentTool {
    /// The full name, `<module>_<action>`.
    pub name: String,
    /// The human title.
    pub title: String,
    /// The title by primary language tag, from the module.
    pub title_in: BTreeMap<String, String>,
    /// [`Self::may_always_confirm`] by primary language tag.
    pub may_always_confirm_in: BTreeMap<String, String>,
    /// The scopes a call needs.
    pub scopes: Vec<String>,
    /// What a call may do.
    pub access: ToolAccess,
    /// Whether a call may send data outside the household.
    pub outside: bool,
    /// Whether the module requires explicit approval for every call.
    pub always_confirm: bool,
    /// When single calls always ask, as the module says it: "when it …".
    pub may_always_confirm: Option<String>,
}

/// What a tool may do to the household's data, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToolAccess {
    /// It only reads.
    See,
    /// It may also change data.
    Change,
    /// It may also delete or overwrite data.
    Delete,
}

impl ToolAccess {
    const fn of(annotations: ToolAnnotations) -> Self {
        if annotations.destructive {
            Self::Delete
        } else if annotations.read_only {
            Self::See
        } else {
            Self::Change
        }
    }
}

impl ConsentTool {
    /// The module that owns it, from the name's prefix.
    fn owner(&self) -> &str {
        self.name
            .split_once('_')
            .map_or(self.name.as_str(), |(module, _)| module)
    }

    fn item(&self, language: &str) -> ConsentItem {
        let t = texts::of(language);
        let primary = primary(language);
        let outside = if self.outside { t.outside } else { "" };
        let confirmation = match &self.may_always_confirm {
            _ if self.always_confirm => t.always.to_owned(),
            Some(when) => match self.may_always_confirm_in.get(primary) {
                Some(when) => (t.sometimes_translated)(when),
                None => (t.sometimes)(when),
            },
            None => String::new(),
        };
        let title = self.title_in.get(primary);
        let item = ConsentItem::new(
            title.unwrap_or(&self.title).clone(),
            format!("{}{outside}{confirmation}", (t.access)(self.access)),
            self.access == ToolAccess::Delete || self.outside,
        );
        match title {
            Some(_) => item.translated(),
            None => item,
        }
    }
}

/// The language of a tag without its region and variants: `de` of `de-x-formal`.
fn primary(language: &str) -> &str {
    language.split('-').next().unwrap_or_default()
}

/// When the agent asks before it changes something, and the choice to let it delete
/// unasked. `None` when it only reads.
fn changes(exposed: &[&ConsentTool], role: Role, t: &texts::Texts) -> Option<ConsentSection> {
    let may_run_unasked = |tool: &ConsentTool, access| {
        tool.access == access
            && !tool.always_confirm
            && !tool.outside
            && !crate::core_tools::always_confirm(&tool.name)
    };
    let has = |access| exposed.iter().any(|tool| may_run_unasked(tool, access));
    let deletes = has(ToolAccess::Delete);
    let mut items = Vec::new();
    if deletes {
        items.push(ConsentItem::note(t.asks_before_deleting, false));
    }
    if has(ToolAccess::Change) {
        let sometimes = exposed.iter().any(|tool| {
            may_run_unasked(tool, ToolAccess::Change) && tool.may_always_confirm.is_some()
        });
        items.push(ConsentItem::note(
            (t.changes_unasked)(deletes, sometimes),
            true,
        ));
    }
    if exposed
        .iter()
        .any(|tool| tool.name == crate::core_tools::REVOKE_LINK_NAME)
    {
        items.push(ConsentItem::note(t.revoking_asks, false));
    }
    if exposed.iter().any(|tool| {
        matches!(
            tool.name.as_str(),
            crate::core_tools::SHARE_NAME
                | crate::core_tools::UPDATE_SHARE_NAME
                | crate::core_tools::UNSHARE_NAME
        )
    }) {
        items.push(ConsentItem::note(t.sharing_asks, false));
    }
    if exposed.iter().any(|tool| tool.outside) {
        let whatever_chosen = deletes && role != Role::Guest;
        items.push(ConsentItem::note((t.outside_asks)(whatever_chosen), false));
    }
    if items.is_empty() {
        return None;
    }
    let section = ConsentSection::new(t.changes, items);
    // Offered only where it changes something, and not to a guest, who cannot let an agent
    // act on the household's data unwatched.
    Some(if deletes && role != Role::Guest {
        section.with_choices(vec![ConsentChoice::new(UNATTENDED, t.unattended, false)])
    } else {
        section
    })
}

/// The person's approval surface for `/mcp`.
pub struct Consent {
    tools: Vec<ConsentTool>,
    approvals: Arc<dyn Approvals>,
    events: Option<Arc<dyn Events>>,
    cache: Option<Arc<Cache>>,
    area_names: BTreeMap<String, BTreeMap<String, String>>,
}

impl std::fmt::Debug for Consent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Consent")
            .field("tools", &self.tools.len())
            .finish_non_exhaustive()
    }
}

impl Consent {
    /// The screen over `tools`, reading approvals from `approvals`.
    #[must_use]
    pub fn new(tools: Vec<ConsentTool>, approvals: Arc<dyn Approvals>) -> Self {
        Self {
            tools,
            approvals,
            events: None,
            cache: None,
            area_names: BTreeMap::new(),
        }
    }

    /// The screen over every tool of `catalog`, with the scopes each call needs and what its
    /// contribution says it may do; a tool without a contribution is shown as one that
    /// can delete.
    #[must_use]
    pub fn for_catalog(catalog: &crate::catalog::Catalog, approvals: Arc<dyn Approvals>) -> Self {
        let tools = catalog
            .entries()
            .map(|entry| {
                let tool = entry.tool();
                ConsentTool {
                    name: entry.name().to_owned(),
                    title: tool.map_or_else(|| entry.name().to_owned(), |tool| tool.title.clone()),
                    title_in: tool.map_or_else(BTreeMap::new, |tool| tool.title_in.clone()),
                    may_always_confirm_in: tool
                        .map_or_else(BTreeMap::new, |tool| tool.may_always_confirm_in.clone()),
                    scopes: entry.scopes().to_vec(),
                    // Without a contribution nothing is known, so assume the most.
                    access: match tool {
                        Some(tool) if !deletes(tool) => ToolAccess::of(tool.annotations),
                        _ => ToolAccess::Delete,
                    },
                    outside: tool.is_some_and(exposes),
                    always_confirm: tool.is_some_and(|tool| tool.always_confirm),
                    may_always_confirm: tool.and_then(|tool| tool.may_always_confirm.clone()),
                }
            })
            .collect();
        Self::new(tools, approvals)
    }

    /// The same screen, emitting [`APPROVAL_CREATED`] through `events`.
    #[must_use]
    pub fn with_events(mut self, events: Arc<dyn Events>) -> Self {
        self.events = Some(events);
        self
    }

    /// The same screen, dropping a changed approval from `cache`, which `/mcp` reads.
    #[must_use]
    pub fn with_cache(mut self, cache: Arc<Cache>) -> Self {
        self.cache = Some(cache);
        self
    }

    /// The same screen, heading each module's tools with its name in the reader's
    /// language: module id, then language, then name.
    #[must_use]
    pub fn with_area_names(mut self, names: BTreeMap<String, BTreeMap<String, String>>) -> Self {
        self.area_names = names;
        self
    }

    /// The heading over the tools of the module `owner`.
    fn area_title(&self, owner: &str, language: &str) -> String {
        let t = texts::of(language);
        if owner == stube_sdk::CORE_ID {
            return t.core_tools.to_owned();
        }
        let primary = primary(language);
        let name = self.area_names.get(owner).and_then(|n| n.get(primary));
        let name = name.cloned().unwrap_or_else(|| {
            let mut letters = owner.chars();
            let first = letters.next().map(|letter| letter.to_ascii_uppercase());
            format!(
                "{}{}",
                first.map_or_else(String::new, String::from),
                letters.as_str()
            )
        });
        (t.area_tools)(&name)
    }

    /// The tools a grant with `scopes` exposes.
    fn exposed(&self, scopes: &[String]) -> Vec<&ConsentTool> {
        let held = scopes.iter().cloned().collect();
        self.tools
            .iter()
            .filter(|tool| tool.scopes.iter().all(|scope| satisfies(&held, scope)))
            .collect()
    }
}

impl ConsentExtension for Consent {
    fn applies_to(&self, resource: &str) -> bool {
        resource == "/mcp"
    }

    fn needs_consent<'a>(
        &'a self,
        account: AccountId,
        client: &'a ClientId,
        household: HouseholdId,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async move {
            let Some(approval) = self.approvals.lookup(household, account, client).await? else {
                return Ok(true);
            };
            let exposed: Vec<String> = self
                .exposed(&approval.scopes)
                .into_iter()
                .map(|tool| tool.name.clone())
                .collect();
            let mut snapshot = approval.tool_snapshot.clone();
            let mut exposed = exposed;
            snapshot.sort_unstable();
            exposed.sort_unstable();
            Ok(snapshot != exposed)
        })
    }

    fn sections(&self, req: &ConsentRequest<'_>) -> Vec<ConsentSection> {
        let t = texts::of(req.language);
        let exposed = self.exposed(req.scopes);
        let changes = changes(&exposed, req.role, t);
        let mut areas: BTreeMap<&str, Vec<ConsentItem>> = BTreeMap::new();
        for tool in exposed {
            areas
                .entry(tool.owner())
                .or_default()
                .push(tool.item(req.language));
        }
        let mut sections: Vec<ConsentSection> = areas
            .into_iter()
            .map(|(owner, items)| ConsentSection::new(self.area_title(owner, req.language), items))
            .collect();
        sections.extend(changes);
        sections
    }

    fn after_grant(&self, req: &ConsentRequest<'_>) {
        if let Some(cache) = &self.cache {
            cache.forget(req.household, req.account, req.client);
        }
    }

    fn on_granted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: &'a ConsentRequest<'a>,
        choices: &'a BTreeMap<String, bool>,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let exposed = self.exposed(req.scopes);
            // Only what the page offered counts, whatever was posted.
            let unattended = choices.get(UNATTENDED) == Some(&true)
                && changes(&exposed, req.role, texts::of(req.language))
                    .is_some_and(|section| !section.choices.is_empty());
            let snapshot = exposed
                .into_iter()
                .map(|tool| tool.name.clone())
                .collect::<Vec<_>>();
            // A renewed grant replaces the active one: the partial unique index allows one
            // live approval per (household, account, client).
            sqlx::query(
                "UPDATE core.mcp_approvals SET revoked_at = now() \
                 WHERE household_id = $1 AND account_id = $2 AND client_id = $3 \
                   AND revoked_at IS NULL",
            )
            .bind(req.household.uuid())
            .bind(req.account.uuid())
            .bind(req.client.as_str())
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not revoke the previous MCP approval");
                Problem::core(stube_sdk::CoreProblem::Internal)
            })?;
            let id = uuid::Uuid::now_v7();
            sqlx::query(
                "INSERT INTO core.mcp_approvals \
                 (id, household_id, account_id, client_id, scopes, tool_snapshot, unattended_writes) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(id)
            .bind(req.household.uuid())
            .bind(req.account.uuid())
            .bind(req.client.as_str())
            .bind(req.scopes)
            .bind(&snapshot)
            .bind(unattended)
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not record an MCP approval");
                Problem::core(stube_sdk::CoreProblem::Internal)
            })?;
            if let Some(events) = &self.events {
                let subject = GlobalId::from_parts("core", "mcp-approval", id)
                    .map_err(|error| Problem::internal(&error))?;
                let data = serde_json::json!({
                    "account_id": req.account.to_string(),
                    "client_id": req.client.as_str(),
                })
                .to_string();
                // The approval exists only with its event: a failed write rolls the grant
                // back, so a client never sees consent succeed without `…approval.created`.
                events
                    .publish(tx, NewEvent::new(APPROVAL_CREATED, subject, data))
                    .await
                    .map_err(|error| {
                        tracing::error!(%error, "could not publish mcp-approval.created");
                        Problem::core(stube_sdk::CoreProblem::Internal)
                    })?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use stube_sdk::Role;

    use crate::approvals::Approval;

    /// Approvals that answer what they were told, and record lookups.
    struct Fixed(Mutex<Option<Approval>>);

    impl Approvals for Fixed {
        fn lookup(
            &self,
            _: HouseholdId,
            _: AccountId,
            _: &ClientId,
        ) -> BoxFuture<'_, Result<Option<Approval>, Problem>> {
            let approval = self.0.lock().unwrap().clone();
            Box::pin(async move { Ok(approval) })
        }
    }

    fn tool(name: &str, title: &str, scope: &str, access: ToolAccess) -> ConsentTool {
        ConsentTool {
            name: name.to_owned(),
            title: title.to_owned(),
            scopes: vec![scope.to_owned()],
            access,
            outside: false,
            title_in: BTreeMap::new(),
            may_always_confirm_in: BTreeMap::new(),
            always_confirm: false,
            may_always_confirm: None,
        }
    }

    fn tools() -> Vec<ConsentTool> {
        vec![
            tool("core_whoami", "Who am I", "core:read", ToolAccess::See),
            tool(
                "files_delete",
                "Delete file",
                "files:write",
                ToolAccess::Delete,
            ),
        ]
    }

    /// The titles, labels and details of every section, one line each.
    fn lines(tools: Vec<ConsentTool>, scopes: &[&str]) -> Vec<String> {
        let consent = Consent::new(tools, Arc::new(Fixed(Mutex::new(None))));
        let scopes: Vec<String> = scopes.iter().map(|&s| s.to_owned()).collect();
        consent
            .sections(&request(&scopes, Role::Member, &ClientId::new("agent")))
            .into_iter()
            .flat_map(|section| {
                let items = section
                    .items
                    .into_iter()
                    .map(|item| format!("{}: {}", item.label, item.detail));
                std::iter::once(format!("# {}", section.title)).chain(items.collect::<Vec<_>>())
            })
            .collect()
    }

    fn request<'a>(scopes: &'a [String], role: Role, client: &'a ClientId) -> ConsentRequest<'a> {
        ConsentRequest::new(
            "/mcp",
            HouseholdId::new(),
            AccountId::new(),
            client,
            scopes,
            role,
        )
    }

    #[test]
    fn the_sections_are_in_the_language_of_the_reader() {
        let catalog = vec![ConsentTool {
            outside: true,
            always_confirm: true,
            ..tool(
                "files_delete",
                "Delete file",
                "files:write",
                ToolAccess::Delete,
            )
        }];
        let consent = Consent::new(catalog, Arc::new(Fixed(Mutex::new(None)))).with_area_names(
            BTreeMap::from([(
                "files".to_owned(),
                BTreeMap::from([("de".to_owned(), "Dateien".to_owned())]),
            )]),
        );
        let scopes = vec!["files:write".to_owned()];
        let client = ClientId::new("agent");
        let sections = |language| {
            consent.sections(&request(&scopes, Role::Member, &client).in_language(language))
        };

        let german = sections("de");
        assert_eq!(german[0].title, "Werkzeuge: Dateien");
        assert_eq!(
            german[0].items[0].detail,
            "darf ansehen, ändern und löschen; außerdem darf es Daten aus deinem Haushalt \
             hinaus senden. Stube fragt immer nach."
        );
        assert_eq!(german[1].title, "Änderungen");
        assert_eq!(
            german[1].items[0].detail,
            "Werkzeuge, die Daten aus deinem Haushalt hinaus senden, fragen immer nach."
        );
        let de = texts::of("de");
        assert_eq!(
            (de.sometimes)("when it rings"),
            ". Stube fragt in bestimmten Fällen immer nach: when it rings."
        );
        assert!(
            de.asks_before_deleting
                .starts_with("Du wirst gefragt, bevor die App ")
        );
        assert!((de.changes_unasked)(true, false).starts_with("Die App kann andere "));
        let formal = sections("de-x-formal");
        assert!(formal[0].items[0].detail.contains("aus Ihrem Haushalt"));
    }

    #[tokio::test]
    async fn needs_consent_without_active_approval() {
        let consent = Consent::new(tools(), Arc::new(Fixed(Mutex::new(None))));

        let needed = consent
            .needs_consent(
                AccountId::new(),
                &ClientId::new("agent"),
                HouseholdId::new(),
            )
            .await
            .unwrap();

        assert!(needed);
    }

    #[tokio::test]
    async fn needs_consent_after_catalog_change() {
        // Approved before `core_whoami` existed: the snapshot is empty.
        let approval = Approval {
            tool_snapshot: Vec::new(),
            scopes: vec!["core:read".to_owned()],
            unattended_writes: false,
            version: 1,
        };
        let consent = Consent::new(tools(), Arc::new(Fixed(Mutex::new(Some(approval)))));

        let needed = consent
            .needs_consent(
                AccountId::new(),
                &ClientId::new("agent"),
                HouseholdId::new(),
            )
            .await
            .unwrap();

        // `files_delete` joined the catalog the scopes expose.
        assert!(needed);
    }

    #[test]
    fn tools_say_per_area_what_they_may_do() {
        let tools = || {
            vec![
                tool(
                    "core_list_households",
                    "List households",
                    "core:read",
                    ToolAccess::See,
                ),
                tool("files_list", "List folder", "files:read", ToolAccess::See),
                tool(
                    "files_write",
                    "Create file",
                    "files:write",
                    ToolAccess::Change,
                ),
                tool(
                    "files_delete",
                    "Delete file",
                    "files:write",
                    ToolAccess::Delete,
                ),
                ConsentTool {
                    outside: true,
                    ..tool(
                        "photos_publish",
                        "Publish album",
                        "photos:write",
                        ToolAccess::Delete,
                    )
                },
            ]
        };
        assert_eq!(
            lines(
                tools(),
                &["core:read", "files:read", "files:write", "photos:write"]
            ),
            [
                "# Account and household tools",
                "List households: can see",
                "# Files tools",
                "List folder: can see",
                "Create file: can see and change",
                "Delete file: can see, change and delete",
                "# Photos tools",
                "Publish album: can see, change and delete, and send data outside your household",
                "# Changes",
                ": It asks you before it uses a tool that can delete or overwrite. If the app cannot ask, \
                 Stube refuses.",
                ": It can make other changes without asking you each time.",
                ": Tools that send data outside your household always ask, whatever you choose \
                 here.",
            ]
        );
        // Nothing to write, so nothing to warn about.
        assert_eq!(
            lines(tools(), &["core:read", "files:read"]),
            [
                "# Account and household tools",
                "List households: can see",
                "# Files tools",
                "List folder: can see",
            ]
        );
    }

    fn asks_when_it_rings(tool: ConsentTool) -> ConsentTool {
        ConsentTool {
            may_always_confirm: Some("when it rings for other people".to_owned()),
            ..tool
        }
    }

    #[test]
    fn a_module_names_its_tools_in_the_language_of_the_reader() {
        let german = |words: &str| BTreeMap::from([("de".to_owned(), words.to_owned())]);
        let add = ConsentTool {
            title_in: german("Termin anlegen"),
            may_always_confirm_in: german("wenn er bei anderen klingelt"),
            ..asks_when_it_rings(tool("demo_add", "Add", "demo:write", ToolAccess::Change))
        };
        let other = asks_when_it_rings(tool(
            "demo_edit",
            "Change",
            "demo:write",
            ToolAccess::Change,
        ));
        let consent = Consent::new(vec![add, other], Arc::new(Fixed(Mutex::new(None))));
        let scopes = vec!["demo:write".to_owned()];
        let client = ClientId::new("agent");
        let request = request(&scopes, Role::Member, &client).in_language("de-x-formal");

        let items = consent.sections(&request).swap_remove(0).items;

        assert_eq!(items[0].label, "Termin anlegen");
        assert_eq!(
            items[0].detail,
            "darf ansehen und ändern. Stube fragt immer nach, wenn er bei anderen klingelt."
        );
        assert!(items[0].translated);
        // A module without German keeps its English words, marked as such.
        assert_eq!(items[1].label, "Change");
        assert!(
            items[1]
                .detail
                .ends_with("nach: when it rings for other people.")
        );
        assert!(!items[1].translated);
    }

    #[test]
    fn consent_says_which_calls_always_ask() {
        let edit = tool("demo_edit", "Change", "demo:write", ToolAccess::Delete);
        let add = tool("demo_add", "Add", "demo:write", ToolAccess::Change);

        let lines = lines(
            vec![asks_when_it_rings(add), asks_when_it_rings(edit)],
            &["demo:write"],
        );

        assert_eq!(
            lines[1..3],
            [
                "Add: can see and change. Stube always asks when it rings for other people.",
                "Change: can see, change and delete. Stube always asks when it rings for other \
                 people.",
            ]
        );
    }

    #[test]
    fn consent_does_not_promise_changes_without_a_question() {
        let add = || tool("demo_add", "Add", "demo:write", ToolAccess::Change);
        let promise = |tools| lines(tools, &["demo:write"]).pop().unwrap();

        assert_eq!(
            promise(vec![asks_when_it_rings(add())]),
            ": It can make these changes without asking you each time, except where a tool above \
             says that Stube always asks."
        );
        assert_eq!(
            promise(vec![add()]),
            ": It can make these changes without asking you each time."
        );
    }

    #[test]
    fn write_lists_the_read_tools_of_its_own_area_only() {
        let catalog = || {
            vec![
                tool("core_admin", "Administer", "core:admin", ToolAccess::See),
                tool("core_whoami", "Who am I", "core:read", ToolAccess::See),
                tool("files_list", "List folder", "files:read", ToolAccess::See),
                tool("photos_list", "List photos", "photos:read", ToolAccess::See),
            ]
        };

        assert_eq!(
            lines(catalog(), &["files:write"]),
            ["# Files tools", "List folder: can see"]
        );
        assert_eq!(
            lines(catalog(), &["core:write"]),
            ["# Account and household tools", "Who am I: can see"]
        );
        // Administration neither follows from another scope nor brings one.
        assert_eq!(lines(catalog(), &["instance:admin"]), Vec::<String>::new());
        assert_eq!(
            lines(catalog(), &["core:admin"]),
            ["# Account and household tools", "Administer: can see"]
        );
    }

    #[tokio::test]
    async fn an_approval_from_before_write_implied_read_is_asked_again() {
        let approval = Approval {
            tool_snapshot: vec!["files_delete".to_owned()],
            scopes: vec!["files:write".to_owned()],
            unattended_writes: false,
            version: 1,
        };
        let mut catalog = tools();
        catalog.push(tool(
            "files_list",
            "List folder",
            "files:read",
            ToolAccess::See,
        ));
        let consent = Consent::new(catalog, Arc::new(Fixed(Mutex::new(Some(approval)))));

        let needed = consent
            .needs_consent(
                AccountId::new(),
                &ClientId::new("agent"),
                HouseholdId::new(),
            )
            .await
            .unwrap();

        assert!(needed);
    }

    #[test]
    fn access_follows_the_annotations() {
        for (read_only, destructive, access) in [
            (true, false, ToolAccess::See),
            (false, false, ToolAccess::Change),
            (false, true, ToolAccess::Delete),
        ] {
            let annotations = ToolAnnotations::new(read_only, destructive, true, false);
            assert_eq!(ToolAccess::of(annotations), access);
        }
    }

    #[test]
    fn the_core_catalog_only_sees() {
        let tools = crate::core_tools::tools().unwrap();
        let catalog = crate::catalog::Catalog::new(
            tools
                .into_iter()
                .map(|tool| (format!("core_{}", tool.action), tool)),
        );
        let consent = Consent::for_catalog(&catalog, Arc::new(Fixed(Mutex::new(None))));
        let scopes = ["core:read".to_owned()];
        let sections = consent.sections(&request(&scopes, Role::Member, &ClientId::new("agent")));
        assert_eq!(sections.len(), 1);
        assert!(
            sections[0]
                .items
                .iter()
                .any(|item| item.label == "List households")
        );
        assert!(sections[0].items.iter().any(|item| {
            item.label == "List household members (includes email addresses if you manage members)"
        }));
        assert!(
            sections[0]
                .items
                .iter()
                .all(|item| item.detail == "can see")
        );
    }

    #[test]
    fn choice_is_offered_when_a_tool_can_delete_and_never_to_guests() {
        let offered = |access, outside, role| {
            let tools = vec![ConsentTool {
                outside,
                ..tool("files_x", "Do it", "files:write", access)
            }];
            let consent = Consent::new(tools, Arc::new(Fixed(Mutex::new(None))));
            let scopes = vec!["files:write".to_owned()];
            consent
                .sections(&request(&scopes, role, &ClientId::new("agent")))
                .into_iter()
                .flat_map(|section| section.choices)
                .collect::<Vec<_>>()
        };

        for role in [Role::Owner, Role::Admin, Role::Member] {
            let choices = offered(ToolAccess::Delete, false, role);
            assert_eq!(
                choices,
                [ConsentChoice::new(UNATTENDED, UNATTENDED_LABEL, false)]
            );
        }
        let none: [ConsentChoice; 0] = [];
        assert_eq!(offered(ToolAccess::Delete, false, Role::Guest), none);
        // Where the box would change nothing, there is none.
        assert_eq!(offered(ToolAccess::Change, false, Role::Member), none);
        assert_eq!(offered(ToolAccess::Delete, true, Role::Member), none);
        assert_eq!(offered(ToolAccess::See, false, Role::Member), none);
    }

    #[test]
    fn changes_that_never_ask_are_said_so() {
        let write = vec![tool(
            "files_write",
            "Create file",
            "files:write",
            ToolAccess::Change,
        )];
        assert_eq!(
            lines(write, &["files:write"]).last().unwrap(),
            ": It can make these changes without asking you each time."
        );
    }
}
