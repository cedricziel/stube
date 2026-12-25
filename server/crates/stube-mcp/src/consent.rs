//! The `/mcp` consent screen (mcp-host design D3 and task 4.3): what is shown, when a
//! grant needs it, and what is recorded when the person agrees.

use std::collections::BTreeMap;
use std::sync::Arc;

use stube_sdk::events::{Events, NewEvent};
use stube_sdk::mcp::{
    ConsentChoice, ConsentExtension, ConsentItem, ConsentRequest, ConsentSection, Exposure,
    ToolAnnotations,
};
use stube_sdk::{
    AccountId, BoxFuture, ClientId, GlobalId, HouseholdId, HouseholdTx, Problem, Role,
};

use crate::approvals::Approvals;

/// The event emitted when an approval is granted.
pub const APPROVAL_CREATED: &str = "dev.stube.core.mcp-approval.created";

/// One tool as the consent screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentTool {
    /// The full name, `<module>_<action>`.
    pub name: String,
    /// The human title.
    pub title: String,
    /// The scopes a call needs.
    pub scopes: Vec<String>,
    /// What a call may do.
    pub access: ToolAccess,
    /// Whether a call may send data outside the household.
    pub outside: bool,
}

/// What a tool may do to the household's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    fn item(&self) -> ConsentItem {
        let access = match self.access {
            ToolAccess::See => "can see",
            ToolAccess::Change => "can see and change",
            ToolAccess::Delete => "can see, change and delete",
        };
        let outside = if self.outside {
            ", and send data outside your household"
        } else {
            ""
        };
        ConsentItem::new(
            self.title.clone(),
            format!("{access}{outside}"),
            self.access == ToolAccess::Delete || self.outside,
        )
    }
}

/// The heading over the tools of the module `owner`.
fn area_title(owner: &str) -> String {
    if owner == stube_sdk::CORE_ID {
        return "Account and household tools".to_owned();
    }
    let mut letters = owner.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    format!(
        "{}{} tools",
        first.map_or_else(String::new, String::from),
        letters.as_str()
    )
}

/// The person's approval surface for `/mcp`.
pub struct Consent {
    tools: Vec<ConsentTool>,
    approvals: Arc<dyn Approvals>,
    events: Option<Arc<dyn Events>>,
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
        }
    }

    /// The screen over every tool of `catalog`, with the scopes each call needs and whether
    /// what its contribution says it may do; a tool without a contribution is shown as one
    /// that changes data.
    #[must_use]
    pub fn for_catalog(catalog: &crate::catalog::Catalog, approvals: Arc<dyn Approvals>) -> Self {
        let tools = catalog
            .entries()
            .map(|entry| {
                let tool = entry.tool();
                ConsentTool {
                    name: entry.name().to_owned(),
                    title: tool.map_or_else(|| entry.name().to_owned(), |tool| tool.title.clone()),
                    scopes: entry.scopes().to_vec(),
                    access: tool
                        .map_or(ToolAccess::Change, |tool| ToolAccess::of(tool.annotations)),
                    outside: tool.is_some_and(|tool| {
                        tool.annotations.open_world
                            || tool.exposure == Exposure::ExposesOutsideHousehold
                    }),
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

    /// The tools a grant with `scopes` exposes.
    fn exposed(&self, scopes: &[String]) -> Vec<&ConsentTool> {
        self.tools
            .iter()
            .filter(|tool| tool.scopes.iter().all(|scope| scopes.contains(scope)))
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
        let exposed = self.exposed(req.scopes);
        let changes = exposed.iter().any(|tool| tool.access != ToolAccess::See);
        let mut areas: BTreeMap<&str, Vec<ConsentItem>> = BTreeMap::new();
        for tool in exposed {
            areas.entry(tool.owner()).or_default().push(tool.item());
        }
        let mut sections: Vec<ConsentSection> = areas
            .into_iter()
            .map(|(owner, items)| ConsentSection::new(area_title(owner), items))
            .collect();
        // A guest cannot let the agent act without them watching, and an agent that only
        // reads has nothing to leave unwatched.
        if changes && req.role != Role::Guest {
            sections.push(
                ConsentSection::new(
                    "When you are away",
                    vec![ConsentItem::new(
                        "Unattended write tools",
                        "the agent may change data while you are not watching",
                        true,
                    )],
                )
                .with_choices(vec![ConsentChoice::new(
                    "unattended_writes",
                    "Allow unattended writes",
                    false,
                )]),
            );
        }
        sections
    }

    fn on_granted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: &'a ConsentRequest<'a>,
        choices: &'a BTreeMap<String, bool>,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let snapshot = self
                .exposed(req.scopes)
                .into_iter()
                .map(|tool| tool.name.clone())
                .collect::<Vec<_>>();
            let unattended = choices.get("unattended_writes").copied().unwrap_or(false)
                && req.role != Role::Guest;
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
                "# When you are away",
                "Unattended write tools: the agent may change data while you are not watching",
            ]
        );
        // Nothing to write, so nothing to leave unwatched.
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
        assert!(
            sections[0]
                .items
                .iter()
                .all(|item| item.detail == "can see")
        );
    }

    #[tokio::test]
    async fn guest_gets_no_unattended_choice() {
        let consent = Consent::new(tools(), Arc::new(Fixed(Mutex::new(None))));
        let scopes = vec!["files:write".to_owned()];

        let sections = consent.sections(&request(&scopes, Role::Guest, &ClientId::new("agent")));

        assert!(sections.iter().all(|section| section.choices.is_empty()));
        // The usual member does see it.
        assert!(
            consent
                .sections(&request(&scopes, Role::Member, &ClientId::new("agent")))
                .iter()
                .any(|section| !section.choices.is_empty())
        );
    }
}
