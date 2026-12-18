//! The `/mcp` consent screen (mcp-host design D3 and task 4.3): what is shown, when a
//! grant needs it, and what is recorded when the person agrees.

use std::collections::BTreeMap;
use std::sync::Arc;

use stube_sdk::events::{Events, NewEvent};
use stube_sdk::mcp::{
    ConsentChoice, ConsentExtension, ConsentItem, ConsentRequest, ConsentSection,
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
    /// The scopes a call needs.
    pub scopes: Vec<String>,
    /// Whether it can delete data.
    pub destructive: bool,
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
    /// its contribution marks it destructive; a tool without a contribution is shown as a
    /// plain one.
    #[must_use]
    pub fn for_catalog(catalog: &crate::catalog::Catalog, approvals: Arc<dyn Approvals>) -> Self {
        let tools = catalog
            .entries()
            .map(|entry| ConsentTool {
                name: entry.name().to_owned(),
                scopes: entry.scopes().to_vec(),
                destructive: entry
                    .tool()
                    .is_some_and(|tool| tool.annotations.destructive),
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
        let items: Vec<ConsentItem> = self
            .exposed(req.scopes)
            .into_iter()
            .map(|tool| {
                ConsentItem::new(
                    tool.name.clone(),
                    if tool.destructive {
                        "deletes data".to_owned()
                    } else {
                        "reads or edits data".to_owned()
                    },
                    tool.destructive,
                )
            })
            .collect();
        let mut sections = vec![ConsentSection::new("The agent may use", items)];
        // A guest cannot let the agent act without them watching.
        if req.role != Role::Guest {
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

    fn tools() -> Vec<ConsentTool> {
        vec![
            ConsentTool {
                name: "core_whoami".to_owned(),
                scopes: vec!["core:read".to_owned()],
                destructive: false,
            },
            ConsentTool {
                name: "files_delete".to_owned(),
                scopes: vec!["files:write".to_owned()],
                destructive: true,
            },
        ]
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

    #[tokio::test]
    async fn lists_tools_for_requested_scopes() {
        let consent = Consent::new(tools(), Arc::new(Fixed(Mutex::new(None))));
        let scopes = vec!["core:read".to_owned(), "files:write".to_owned()];

        let sections = consent.sections(&request(&scopes, Role::Member, &ClientId::new("agent")));

        let names: Vec<&str> = sections[0]
            .items
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(names, ["core_whoami", "files_delete"]);
        assert!(sections[0].items[1].destructive);
        assert!(sections.iter().any(|section| !section.choices.is_empty()));
    }

    #[tokio::test]
    async fn guest_gets_no_unattended_choice() {
        let consent = Consent::new(tools(), Arc::new(Fixed(Mutex::new(None))));
        let scopes = vec!["core:read".to_owned()];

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
