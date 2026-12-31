//! The `/mcp` consent extension of the MCP host, spied on: identity's pages and token
//! endpoint run against the real [`Consent`] and the real `core.mcp_approvals`, while the
//! spy counts what identity asked and can fail a grant after the approval was written.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use stube_mcp::approvals::PgApprovals;
use stube_mcp::consent::{Consent, ConsentTool, ToolAccess};
use stube_sdk::mcp::{ConsentChoice, ConsentExtension, ConsentRequest, ConsentSection};
use stube_sdk::{AccountId, BoxFuture, ClientId, HouseholdId, HouseholdTx, Problem};

use super::Fixture;

/// The tool the spy's catalog lists for `files:read`.
pub const READ_TOOL: &str = "files_list";
/// Its title.
pub const READ_TITLE: &str = "List folder";
/// The tool it lists for `files:write`; it can delete data.
pub const WRITE_TOOL: &str = "files_delete";
/// Its title.
pub const WRITE_TITLE: &str = "Delete file";

/// A choice the spy adds to the real extension's sections.
pub const CHOICE: &str = "extra";
/// Its label.
pub const CHOICE_LABEL: &str = "Allow the extra";

/// The real extension with one choice added, counting its calls.
#[derive(Debug)]
pub struct Spy {
    inner: Consent,
    /// Calls of `needs_consent`.
    pub needs: AtomicUsize,
    /// Calls of `on_granted`.
    pub granted: AtomicUsize,
    /// The choices the last `on_granted` was given.
    pub choices: std::sync::Mutex<BTreeMap<String, bool>>,
    /// Fails `on_granted` after the approval was inserted, as a late error would.
    pub fail_after_insert: AtomicBool,
}

impl Spy {
    /// Attaches a spy over the real extension to `fx`: the approvals tables exist, the
    /// catalog holds a read and a destructive write tool.
    pub async fn attach(fx: &Fixture) -> Arc<Self> {
        stube_db::migrate::migrate(fx.db(), &[stube_mcp::migrations()])
            .await
            .unwrap();
        let tools = vec![
            ConsentTool {
                name: READ_TOOL.to_owned(),
                title: READ_TITLE.to_owned(),
                title_in: [("de".to_owned(), "Datei lesen".to_owned())].into(),
                may_always_confirm_in: BTreeMap::default(),
                scopes: vec!["files:read".to_owned()],
                access: ToolAccess::See,
                outside: false,
                always_confirm: false,
                may_always_confirm: None,
            },
            ConsentTool {
                name: WRITE_TOOL.to_owned(),
                title: WRITE_TITLE.to_owned(),
                title_in: BTreeMap::default(),
                may_always_confirm_in: BTreeMap::default(),
                scopes: vec!["files:write".to_owned()],
                access: ToolAccess::Delete,
                outside: false,
                always_confirm: false,
                may_always_confirm: None,
            },
        ];
        let spy = Arc::new(Self {
            inner: Consent::new(tools, Arc::new(PgApprovals::new(fx.db().clone()))),
            needs: AtomicUsize::new(0),
            granted: AtomicUsize::new(0),
            choices: std::sync::Mutex::default(),
            fail_after_insert: AtomicBool::new(false),
        });
        fx.consent.set(vec![spy.clone()]);
        spy
    }

    /// How often `on_granted` ran.
    pub fn granted_calls(&self) -> usize {
        self.granted.load(Ordering::SeqCst)
    }

    /// How often `needs_consent` ran.
    pub fn needs_calls(&self) -> usize {
        self.needs.load(Ordering::SeqCst)
    }
}

impl ConsentExtension for Spy {
    fn applies_to(&self, resource: &str) -> bool {
        self.inner.applies_to(resource)
    }

    fn needs_consent<'a>(
        &'a self,
        account: AccountId,
        client: &'a ClientId,
        household: HouseholdId,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        self.needs.fetch_add(1, Ordering::SeqCst);
        self.inner.needs_consent(account, client, household)
    }

    fn sections(&self, req: &ConsentRequest<'_>) -> Vec<ConsentSection> {
        let mut sections = self.inner.sections(req);
        sections.push(
            ConsentSection::new("Extras", Vec::new()).with_choices(vec![ConsentChoice::new(
                CHOICE,
                CHOICE_LABEL,
                false,
            )]),
        );
        sections
    }

    fn on_granted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: &'a ConsentRequest<'a>,
        choices: &'a BTreeMap<String, bool>,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        self.granted.fetch_add(1, Ordering::SeqCst);
        self.choices.lock().unwrap().clone_from(choices);
        Box::pin(async move {
            self.inner.on_granted(tx, req, choices).await?;
            if self.fail_after_insert.load(Ordering::SeqCst) {
                return Err(Problem::core(stube_sdk::CoreProblem::Internal));
            }
            Ok(())
        })
    }
}

/// The active approvals as `(client id, scopes, tool snapshot, unattended writes)`.
pub async fn approvals(fx: &Fixture) -> Vec<(String, Vec<String>, Vec<String>, bool)> {
    let mut conn = <sqlx::PgConnection as sqlx::Connection>::connect(fx.test_db.admin_url())
        .await
        .unwrap();
    sqlx::query_as(
        "SELECT client_id, scopes, tool_snapshot, unattended_writes FROM core.mcp_approvals \
         WHERE revoked_at IS NULL ORDER BY client_id",
    )
    .fetch_all(&mut conn)
    .await
    .unwrap()
}

/// An extension that answers `needs_consent` as told and remembers what it was asked.
#[derive(Debug)]
pub struct Answering {
    /// What `needs_consent` answers; `None` fails.
    pub answer: Option<bool>,
    /// What it was asked, as (account, client, household).
    pub asked: std::sync::Mutex<Vec<(AccountId, String, HouseholdId)>>,
}

impl Answering {
    /// An extension that answers `answer`.
    #[must_use]
    pub fn new(answer: Option<bool>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// The households it was asked about, in order.
    #[must_use]
    pub fn households(&self) -> Vec<HouseholdId> {
        self.asked.lock().unwrap().iter().map(|ask| ask.2).collect()
    }
}

impl ConsentExtension for Answering {
    fn applies_to(&self, resource: &str) -> bool {
        resource == "/mcp"
    }

    fn needs_consent<'a>(
        &'a self,
        account: AccountId,
        client: &'a ClientId,
        household: HouseholdId,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        self.asked
            .lock()
            .unwrap()
            .push((account, client.as_str().to_owned(), household));
        let answer = self.answer;
        Box::pin(
            async move { answer.ok_or_else(|| Problem::core(stube_sdk::CoreProblem::Internal)) },
        )
    }

    fn sections(&self, _: &ConsentRequest<'_>) -> Vec<ConsentSection> {
        Vec::new()
    }

    fn on_granted<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a ConsentRequest<'a>,
        _: &'a BTreeMap<String, bool>,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Ok(()) })
    }
}
