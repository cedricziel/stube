//! Confirmation of destructive tools (mcp-host design D5): whether a call may run, must ask
//! the person first, or is refused, and the sealed single-use state that ties an answer to
//! the call it was given for.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::StatusCode;
use rmcp::RoleServer;
use rmcp::model::{
    ElicitRequest, ElicitRequestParams, ElicitResult, ElicitationAction, ElicitationSchema,
    InputRequest, InputRequiredResult, InputResponses,
};
use rmcp::service::RequestContext;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stube_db::{Db, DbError, ModuleTxSource};
use stube_sdk::mcp::{CallConfirmation, Exposure, ToolSpec};
use stube_sdk::principal::Scopes;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::sealer::Sealer;
use stube_sdk::{
    AccountId, BoxFuture, ClientId, CoreProblem, GlobalId, HouseholdId, ObjectSummary, Principal,
    Problem, Role,
};
use uuid::Uuid;

use crate::approvals::{Approval, Approvals};
use crate::auth::Recheck;
use crate::catalog::satisfies;
use crate::consent::unattended_choice;

mod shares;

/// The purpose the confirmation state is sealed for.
pub const STATE_PURPOSE: &str = "mcp/confirmation-state/v1";

/// How long a question can be answered.
pub const STATE_TTL: Duration = Duration::from_mins(5);

/// How many calls of one person's client may wait for an answer at the same time.
const MAX_WAITING: usize = 5;

/// How often used confirmations are cleaned up.
const SWEEP_EVERY: Duration = Duration::from_hours(1);

/// The type URI of a refusal because the client cannot ask.
pub const REQUIRED: &str = "urn:stube:problem:mcp:confirmation-required";

/// The type URI of a refusal by the person.
pub const DECLINED: &str = "urn:stube:problem:mcp:confirmation-declined";

/// The key of the one question in `inputRequests` and of its answer.
const QUESTION: &str = "confirm";

/// The most global IDs a question names; the rest are counted.
const MAX_IDS: usize = 10;

/// The most characters of an object's name that a question shows.
const MAX_NAME: usize = 60;
/// The most characters of what a module calls its target, which can also say who has it and
/// what changes.
pub const MAX_TARGET: usize = 240;

/// Looks up the objects a question names.
pub trait Names: Send + Sync {
    /// The summaries of `ids` that `principal` may view, in any order.
    fn resolve<'a>(
        &'a self,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>>;

    /// The member `account` of `principal`'s household. `None` for everyone else, and when
    /// the lookup fails.
    fn member<'a>(
        &'a self,
        principal: &'a Principal,
        account: AccountId,
    ) -> BoxFuture<'a, Option<Member>>;

    /// The language that `principal` chose, as a BCP 47 tag. `None` without a choice, when
    /// pages follow the browser, and when the lookup fails.
    fn language<'a>(&'a self, principal: &'a Principal) -> BoxFuture<'a, Option<String>>;
}

/// A person whom a question names.
#[derive(Debug, Clone)]
pub struct Member {
    /// The name that they chose.
    pub name: String,
    /// Whether they are a guest now.
    pub guest: bool,
}

/// Which confirmations were used.
pub trait Nonces: Send + Sync {
    /// Marks `nonce` as used until `expires`; `false` when it already was.
    fn claim(
        &self,
        household: HouseholdId,
        nonce: Uuid,
        expires: u64,
    ) -> BoxFuture<'_, Result<bool, Problem>>;

    /// Forgets `nonce`, after the tool refused the call it was claimed for.
    fn release(&self, household: HouseholdId, nonce: Uuid) -> BoxFuture<'_, Result<(), Problem>>;
}

/// The used confirmations in `core.mcp_confirmations`.
#[derive(Debug, Clone)]
pub struct PgNonces {
    source: ModuleTxSource,
}

impl PgNonces {
    /// The store over `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self {
            source: ModuleTxSource::core(db),
        }
    }
}

fn store_error(error: &sqlx::Error) -> Problem {
    stube_sdk::database::note(error);
    tracing::error!(%error, "could not record an MCP confirmation");
    Problem::core(CoreProblem::Internal)
}

impl Nonces for PgNonces {
    fn claim(
        &self,
        household: HouseholdId,
        nonce: Uuid,
        expires: u64,
    ) -> BoxFuture<'_, Result<bool, Problem>> {
        Box::pin(async move {
            let scope = TxScope::for_job(household, "core.mcp.confirm");
            let mut tx = self.source.begin(&scope).await?;
            let claimed = sqlx::query(
                "INSERT INTO core.mcp_confirmations (nonce, household_id, expires_at) \
                 VALUES ($1, $2, to_timestamp($3::bigint)) ON CONFLICT (nonce) DO NOTHING",
            )
            .bind(nonce)
            .bind(household.uuid())
            .bind(i64::try_from(expires).unwrap_or(i64::MAX))
            .execute(tx.conn())
            .await
            .map_err(|error| store_error(&error))?
            .rows_affected()
                == 1;
            tx.commit().await?;
            Ok(claimed)
        })
    }

    fn release(&self, household: HouseholdId, nonce: Uuid) -> BoxFuture<'_, Result<(), Problem>> {
        Box::pin(async move {
            let scope = TxScope::for_job(household, "core.mcp.confirm");
            let mut tx = self.source.begin(&scope).await?;
            sqlx::query("DELETE FROM core.mcp_confirmations WHERE nonce = $1")
                .bind(nonce)
                .execute(tx.conn())
                .await
                .map_err(|error| store_error(&error))?;
            tx.commit().await?;
            Ok(())
        })
    }
}

/// What an answer is only good for: this call, by this client, until `exp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    nonce: Uuid,
    account: String,
    client: String,
    household: String,
    tool: String,
    args: [u8; 32],
    exp: u64,
    /// The module required the question for this call, so it said what it reaches. One from
    /// before this was known counts as if it had not.
    #[serde(default)]
    always: bool,
}

impl State {
    /// Whether an answer to this question is one to the question that `call` needs at `now`.
    fn is_for(&self, call: &Self, now: u64) -> bool {
        let same = Self {
            nonce: self.nonce,
            exp: self.exp,
            always: self.always,
            ..call.clone()
        };
        self.exp > now && (self.always || !call.always) && *self == same
    }
}

/// Whose calls wait: one person's client in one household.
type Waiter = (HouseholdId, AccountId, ClientId);

/// How many calls wait for an answer, for each client that has any.
#[derive(Default)]
struct Waiting(Mutex<HashMap<Waiter, usize>>);

impl Waiting {
    /// A place for one more call of `who`, until it is dropped; `None` when all are taken.
    fn enter(self: &Arc<Self>, who: Waiter) -> Option<Place> {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let count = waiting.entry(who.clone()).or_default();
        if *count >= MAX_WAITING {
            return None;
        }
        *count += 1;
        Some(Place {
            waiting: Arc::clone(self),
            who,
        })
    }
}

/// One waiting call.
struct Place {
    waiting: Arc<Waiting>,
    who: Waiter,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut waiting = self
            .waiting
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = waiting.get_mut(&self.who) {
            *count -= 1;
            if *count == 0 {
                waiting.remove(&self.who);
            }
        }
    }
}

/// Seals questions and checks their answers.
#[derive(Clone)]
pub struct Confirm {
    sealer: Arc<dyn Sealer>,
    nonces: Arc<dyn Nonces>,
    approvals: Arc<dyn Approvals>,
    names: Arc<dyn Names>,
    waiting: Arc<Waiting>,
}

impl std::fmt::Debug for Confirm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Confirm").finish_non_exhaustive()
    }
}

/// The call being decided.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The tool's full name.
    pub name: &'a str,
    /// The module that owns it.
    pub owner: &'a str,
    /// The scopes it requires.
    pub scopes: &'a [String],
    /// Its contribution.
    pub tool: &'a ToolSpec,
    /// The arguments, without the idempotency key.
    pub args: &'a Value,
    /// Their keyed hash.
    pub args_hmac: [u8; 32],
    /// Whether the call only repeats a stored result. It changes nothing, so the person is
    /// not asked again, but the approval still has to cover it.
    pub replayed: bool,
    /// Asks the module what the call changes. Without it, the question names only objects
    /// with a global ID.
    pub target: Option<Target<'a>>,
}

/// Where a question gets the name of an object that no global ID names.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    /// Reaches the module.
    pub dispatch: &'a dyn crate::pipeline::Dispatch,
    /// Who calls.
    pub ctx: &'a dyn stube_sdk::mcp::ToolCallCtx,
}

impl std::fmt::Debug for Target<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target").finish_non_exhaustive()
    }
}

/// How a client can show a question.
#[derive(Debug, Clone, Copy)]
pub enum Asking<'a> {
    /// It cannot.
    Never,
    /// It gets the question as the result and sends the call again with the answer.
    Again,
    /// It answers while the call waits, as sessions before 2026-07-28 do.
    Waiting(&'a RequestContext<RoleServer>),
}

/// Who calls, and what came back from an earlier question.
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    /// The caller.
    pub principal: &'a Principal,
    /// How the client can be asked.
    pub asking: Asking<'a>,
    /// The state the client returned.
    pub state: Option<&'a str>,
    /// The answers it returned.
    pub responses: Option<&'a InputResponses>,
}

/// What to do with a call.
#[derive(Debug, Clone)]
pub enum Decision {
    /// Run it.
    Run,
    /// Run it on this confirmation, now used; release it if the tool refuses.
    Confirmed(Uuid),
    /// Ask first.
    Ask(Box<InputRequiredResult>),
    /// Do not run it.
    Refuse(Problem),
    /// The approval stored now does not cover the tool.
    Unapproved,
}

/// Whether `approval` lists the tool of `request` and holds every scope it requires.
fn covers(approval: &Approval, request: Request<'_>) -> bool {
    let held: Scopes = approval.scopes.iter().map(String::as_str).collect();
    approval
        .tool_snapshot
        .iter()
        .any(|tool| tool == request.name)
        && request.scopes.iter().all(|scope| satisfies(&held, scope))
}

/// Whether a call of `tool` can put data outside the household; no standing approval
/// covers that.
pub(crate) fn exposes(tool: &ToolSpec) -> bool {
    tool.annotations.open_world || tool.exposure == Exposure::ExposesOutsideHousehold
}

/// Whether a call of `tool` can delete or overwrite data. Either way a contribution can say
/// so is enough: when the two disagree, asking once too often is the safe side.
pub(crate) fn deletes(tool: &ToolSpec) -> bool {
    tool.annotations.destructive || tool.exposure == Exposure::DeletesData
}

/// Whether a call of `tool` needs the person's agreement, standing or for this call.
#[must_use]
pub fn needs_confirmation(tool: &ToolSpec) -> bool {
    tool.always_confirm || deletes(tool) || exposes(tool)
}

/// Whether the module of `tool` requires the person's agreement for this call, which no
/// standing approval covers. Only a tool that says so on the consent costs the question, and
/// without a `target` to ask, the answer is yes.
pub(crate) async fn always_asks(
    tool: &ToolSpec,
    owner: &str,
    args: &Value,
    target: Option<Target<'_>>,
) -> bool {
    if tool.may_always_confirm.is_none() {
        return false;
    }
    let Some(Target { dispatch, ctx }) = target else {
        return true;
    };
    dispatch.confirmation(owner, &tool.action, ctx, args).await != CallConfirmation::AsTool
}

/// The refusal for a client that cannot ask, in words the person can act on. A guest is
/// not offered the choice on the consent, and it does not cover a call that `always` asks, so
/// the refusal does not send them there. The choice is named as the consent page shows it in
/// the person's `language`.
#[must_use]
pub fn required(
    tool: &ToolSpec,
    role: Option<Role>,
    always: bool,
    language: Option<&str>,
) -> Problem {
    let next = if exposes(tool) {
        "This tool can send data outside your household, so it needs an app that can ask."
            .to_owned()
    } else if always
        || tool.always_confirm
        || role == Some(Role::Guest)
        || matches!(
            tool.action.as_str(),
            crate::core_tools::REVOKE_SHARE_LINK
                | crate::core_tools::SHARE
                | crate::core_tools::UPDATE_SHARE
                | crate::core_tools::UNSHARE
        )
    {
        "It needs an app that can ask.".to_owned()
    } else {
        format!(
            "To allow it, connect the app to Stube again and tick {}.",
            unattended_choice(language)
        )
    };
    Problem::module(
        "mcp",
        "confirmation-required",
        StatusCode::FORBIDDEN,
        "Confirmation required",
    )
    .with_detail(format!(
        "Stube did not run \"{}\", because this app cannot show you a question first. {next}",
        tool.title
    ))
}

fn declined(tool: &ToolSpec) -> Problem {
    Problem::module(
        "mcp",
        "confirmation-declined",
        StatusCode::CONFLICT,
        "Confirmation declined",
    )
    .with_detail(format!(
        "\"{}\" did not run, because it was not confirmed.",
        tool.title
    ))
}

fn too_many(tool: &ToolSpec) -> Problem {
    Problem::core(CoreProblem::RateLimited).with_detail(format!(
        "\"{}\" did not run, because this app already waits for your answer to {MAX_WAITING} \
         questions. Answer one of them first.",
        tool.title
    ))
}

/// The objects a call names, told apart by where its arguments name them.
#[derive(Default)]
struct Targets {
    /// Named on their own, such as the album of a call.
    single: Vec<GlobalId>,
    /// Named in a list: the argument it belongs to and its objects.
    lists: Vec<(String, Vec<GlobalId>)>,
}

impl Targets {
    fn of(args: &Value) -> Self {
        let mut targets = Self::default();
        for (field, value) in args.as_object().into_iter().flatten() {
            let mut listed = Vec::new();
            targets.collect(value, false, &mut listed);
            once(&mut listed);
            if !listed.is_empty() {
                targets.lists.push((field.clone(), listed));
            }
        }
        once(&mut targets.single);
        targets
    }

    /// Finds every global ID in `value`; `listed` takes those within an array.
    fn collect(&mut self, value: &Value, in_list: bool, listed: &mut Vec<GlobalId>) {
        match value {
            Value::String(text) => {
                if let Ok(id) = text.parse::<GlobalId>() {
                    let found = if in_list { listed } else { &mut self.single };
                    found.push(id);
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.collect(item, true, listed);
                }
            }
            Value::Object(map) => {
                for item in map.values() {
                    self.collect(item, in_list, listed);
                }
            }
            _ => {}
        }
    }
}

/// Drops the repeats in `ids`.
fn once(ids: &mut Vec<GlobalId>) {
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
}

/// What the objects `ids` of the list argument `field` are called: the `title` the tool
/// gives the argument in its input schema, else their type.
fn plural(tool: &ToolSpec, field: &str, ids: &[GlobalId]) -> String {
    let title = tool.input_schema["properties"][field]["title"].as_str();
    let kind = ids[0].type_name();
    match title {
        Some(title) => title.to_owned(),
        None if ids.iter().all(|id| id.type_name() == kind) => format!("{kind}s"),
        None => "objects".to_owned(),
    }
}

/// Whether `c` could hide or reorder what stands around it, or end its line.
fn hides_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// `title` as a question may show it between quotes: on one line, without characters that
/// hide text or could close the quotes, and at most `max` characters long. `None` when nothing
/// is left.
fn harmless(title: &str, max: usize) -> Option<String> {
    let plain: String = title
        .chars()
        .filter(|c| c.is_whitespace() || !hides_text(*c))
        .map(|c| match c {
            '"' | '\u{201C}'..='\u{201F}' | '\u{2033}' | '\u{2036}' | '\u{FF02}' => '\'',
            c => c,
        })
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name: String = words.chars().take(max).collect();
    if name.len() < words.len() {
        name.push('…');
    }
    (!name.is_empty()).then_some(name)
}

/// One object of a question: its type and what Stube knows about it, then its name, which
/// somebody may have written to talk the person into agreeing, and its ID.
fn object(id: &GlobalId, summary: Option<&ObjectSummary>) -> String {
    let kind = id.type_name();
    let Some((summary, name)) = summary.and_then(|s| Some((s, harmless(&s.title, MAX_NAME)?)))
    else {
        return format!("{kind} {id}");
    };
    let by = if summary.by_others {
        " (added or changed by someone else)"
    } else {
        ""
    };
    format!("{kind}{by} \"{name}\" ({id})")
}

/// The question: the tool's title, `own` as the module's word for what is changed, every
/// object named on its own, then how many each list holds and its first [`MAX_IDS`], each
/// on its own line. The assistant can put an ID into any text, so with `own` the others only
/// follow it.
fn message(
    tool: &ToolSpec,
    own: Option<String>,
    targets: &Targets,
    summaries: &HashMap<GlobalId, ObjectSummary>,
) -> String {
    let mut parts: Vec<String> = targets
        .single
        .iter()
        .map(|id| object(id, summaries.get(id)))
        .collect();
    parts.extend(targets.lists.iter().map(|(field, ids)| {
        let mut shown: Vec<String> = ids.iter().take(MAX_IDS).map(ToString::to_string).collect();
        if let Some(more) = ids.len().checked_sub(MAX_IDS).filter(|more| *more > 0) {
            shown.push(format!("and {more} more"));
        }
        let what = plural(tool, field, ids);
        format!("{what} ({}): {}", ids.len(), shown.join(", "))
    }));
    let others = parts.join("\n");
    match (own, parts.is_empty()) {
        (Some(own), true) => format!("{}: {own}", tool.title),
        (Some(own), false) => format!("{}: {own}\nAlso named: {others}", tool.title),
        (None, true) => format!("{}?", tool.title),
        (None, false) => format!("{}: {others}", tool.title),
    }
}

/// The form that asks `message`.
fn question(message: String) -> Result<ElicitRequestParams, Problem> {
    let schema = ElicitationSchema::builder()
        .required_bool(QUESTION)
        .build()
        .map_err(|_| Problem::core(CoreProblem::Internal))?;
    Ok(ElicitRequestParams::FormElicitationParams {
        meta: None,
        message,
        requested_schema: schema,
    })
}

/// Whether the person agreed, not just closed or sent the form.
fn agreed(result: &ElicitResult) -> bool {
    result.action == ElicitationAction::Accept
        && result
            .content
            .as_ref()
            .and_then(|content| content.get(QUESTION))
            .and_then(Value::as_bool)
            == Some(true)
}

/// The person's answer: `None` when there is none that can be read.
fn answer(responses: Option<&InputResponses>) -> Option<bool> {
    let result = serde_json::from_value(responses?.get(QUESTION)?.clone()).ok()?;
    Some(agreed(&result))
}

/// Asks while the call waits. No answer within [`STATE_TTL`], a lost connection and a
/// cancelled call all count as "no".
async fn ask_waiting(
    context: &RequestContext<RoleServer>,
    message: String,
) -> Result<bool, Problem> {
    let asked = context
        .peer
        .create_elicitation_with_timeout(question(message)?, Some(STATE_TTL));
    let answered = tokio::select! {
        () = context.ct.cancelled() => return Ok(false),
        answered = asked => answered,
    };
    Ok(match answered {
        Ok(result) => agreed(&result),
        Err(error) => {
            tracing::debug!(%error, "an MCP confirmation was not answered");
            false
        }
    })
}

/// Deletes the used confirmations whose question expired over an hour ago, in every
/// household; returns how many. The hour covers a database clock ahead of the server's: a
/// used answer must never be forgotten while the server still accepts it.
///
/// # Errors
///
/// When the database fails.
pub async fn sweep_expired(db: &Db) -> Result<u64, DbError> {
    let mut tx = db.instance_tx().await?;
    let deleted = sqlx::query(
        "DELETE FROM core.mcp_confirmations WHERE expires_at < now() - interval '1 hour'",
    )
    .execute(tx.conn())
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(deleted)
}

impl Confirm {
    /// Confirmations sealed by `sealer` and used up in `nonces`. `approvals` is read for
    /// every decision, not through the request cache: a person who just changed the choice
    /// on the consent sees it applied to the next call.
    #[must_use]
    pub fn new(
        sealer: Arc<dyn Sealer>,
        nonces: Arc<dyn Nonces>,
        approvals: Arc<dyn Approvals>,
        names: Arc<dyn Names>,
    ) -> Self {
        Self {
            sealer,
            nonces,
            approvals,
            names,
            waiting: Arc::default(),
        }
    }

    /// Runs [`sweep_expired`] on `db` now and every hour, until `confirm` is dropped.
    pub fn spawn_sweeper(confirm: &Arc<Self>, db: Db) {
        let confirm = Arc::downgrade(confirm);
        tokio::spawn(async move {
            let mut ticks = tokio::time::interval(SWEEP_EVERY);
            loop {
                ticks.tick().await;
                if confirm.strong_count() == 0 {
                    return;
                }
                if let Err(error) = sweep_expired(&db).await {
                    tracing::warn!(%error, "could not sweep used MCP confirmations");
                }
            }
        });
    }

    /// Decides a call at `now`.
    ///
    /// # Errors
    ///
    /// `unauthenticated` when the approval was revoked, and `internal` when the caller has
    /// no household, account or client, or the state cannot be sealed or recorded.
    pub async fn decide(
        &self,
        request: Request<'_>,
        caller: Caller<'_>,
        now: SystemTime,
    ) -> Result<Decision, Problem> {
        let tool = request.tool;
        // A stored result asks nobody again, but still needs the approval.
        let target = request.target.filter(|_| !request.replayed);
        let always = always_asks(tool, request.owner, request.args, target).await;
        if !always && !needs_confirmation(tool) {
            return Ok(Decision::Run);
        }
        let internal = || Problem::core(CoreProblem::Internal);
        let (Some(household), Some(account), Some(client)) = (
            caller.principal.household_id(),
            caller.principal.account_id(),
            caller.principal.client_id(),
        ) else {
            return Err(internal());
        };
        let Some(approval) = self.approvals.lookup(household, account, client).await? else {
            return Err(Problem::core(CoreProblem::Unauthenticated));
        };
        // The request was let in on a cached approval; the stored one decides as a whole.
        if !covers(&approval, request) {
            return Ok(Decision::Unapproved);
        }
        if request.replayed {
            return Ok(Decision::Run);
        }
        let write = format!("{}:write", request.owner);
        // Guests are not offered the choice, so it stops counting when a member becomes one.
        let may_leave_unwatched = caller
            .principal
            .membership_role()
            .is_some_and(|role| role != Role::Guest);
        // A core grant alone cannot authorize an unattended change in a
        // linked module. Its identity is only known inside the transaction.
        if !always
            && !tool.always_confirm
            && !exposes(tool)
            && !crate::core_tools::always_confirm(request.name)
            && approval.unattended_writes
            && may_leave_unwatched
            && approval.scopes.contains(&write)
            && caller.principal.scopes().has(&write)
        {
            return Ok(Decision::Run);
        }
        if matches!(caller.asking, Asking::Never) {
            let language = self.names.language(caller.principal).await;
            return Ok(Decision::Refuse(required(
                tool,
                caller.principal.membership_role(),
                always,
                language.as_deref(),
            )));
        }
        if let Asking::Waiting(context) = caller.asking {
            let who = (household, account, client.clone());
            let Some(place) = self.waiting.enter(who) else {
                return Ok(Decision::Refuse(too_many(tool)));
            };
            let message = self.message(request, caller.principal).await;
            let agreed = ask_waiting(context, message).await?;
            drop(place);
            if !agreed {
                return Ok(Decision::Refuse(declined(tool)));
            }
            return self
                .still_admitted(context, request, caller.principal, always)
                .await;
        }
        let now = now
            .duration_since(UNIX_EPOCH)
            .map_err(|_| internal())?
            .as_secs();
        let fresh = State {
            nonce: Uuid::now_v7(),
            account: account.to_string(),
            client: client.as_str().to_owned(),
            household: household.to_string(),
            tool: request.name.to_owned(),
            args: request.args_hmac,
            exp: now + STATE_TTL.as_secs(),
            always,
        };
        if let Some(asked) = caller.state.and_then(|state| self.open(household, state))
            && asked.is_for(&fresh, now)
        {
            match answer(caller.responses) {
                Some(false) => return Ok(Decision::Refuse(declined(tool))),
                Some(true) if self.nonces.claim(household, asked.nonce, asked.exp).await? => {
                    return Ok(Decision::Confirmed(asked.nonce));
                }
                Some(true) | None => {}
            }
        }
        let message = self.message(request, caller.principal).await;
        let question = InputRequest::Elicitation(ElicitRequest::new(question(message)?));
        Ok(Decision::Ask(Box::new(InputRequiredResult::new(
            Some([(QUESTION.to_owned(), question)].into_iter().collect()),
            Some(self.seal(household, &fresh)?),
        ))))
    }

    /// The question for a share that `asked` says with IDs and roles only. When someone
    /// gains access and the object's module says to what, that comes first, and last the
    /// name of the person, which they chose themselves.
    async fn shared(&self, request: Request<'_>, principal: &Principal, asked: String) -> String {
        let Some(gain) = shares::Gain::of(request.name, request.args) else {
            return asked;
        };
        let module = gain.object.module();
        // Without this the call will be refused, and the question must not tell what is there.
        if !satisfies(principal.scopes(), &format!("{module}:write")) {
            return asked;
        }
        let Some(Target { dispatch, ctx }) = request.target else {
            return asked;
        };
        let said = dispatch
            .target(module, request.name, ctx, request.args)
            .await;
        let Some(said) = said.and_then(|said| harmless(&said, MAX_TARGET)) else {
            return asked;
        };
        let member = match gain.account {
            Some(account) => self.names.member(principal, account).await,
            None => None,
        };
        let guest = member.as_ref().is_some_and(|member| member.guest);
        let name = member.and_then(|member| harmless(&member.name, MAX_NAME));
        gain.question(&said, guest, name.as_deref())
    }

    /// The question for `request`, with the names that `principal` may see and its app may
    /// read. An object without one, also when the lookup fails, shows as its ID.
    async fn message(&self, request: Request<'_>, principal: &Principal) -> String {
        if let Some(asked) = shares::question(request.name, request.args) {
            return self.shared(request, principal, asked).await;
        }
        let mut targets = Targets::of(request.args);
        let own = match request.target {
            Some(Target { dispatch, ctx }) => {
                let action = &request.tool.action;
                dispatch
                    .target(request.owner, action, ctx, request.args)
                    .await
            }
            None => None,
        };
        let own = own.map(|name| {
            let name = harmless(&name, MAX_TARGET).map_or_else(
                || "something without a readable name".to_owned(),
                |name| format!("\"{name}\""),
            );
            // Still shown, but not as if it were another object.
            match request.args["id"].as_str().map(str::parse::<GlobalId>) {
                Some(Ok(id)) => {
                    targets.single.retain(|other| *other != id);
                    format!("{name} ({id})")
                }
                _ => name,
            }
        });
        let readable: Vec<GlobalId> = targets
            .single
            .iter()
            .filter(|id| satisfies(principal.scopes(), &format!("{}:read", id.module())))
            .take(MAX_IDS)
            .cloned()
            .collect();
        let found = if readable.is_empty() {
            Vec::new()
        } else {
            self.names
                .resolve(principal, &readable)
                .await
                .unwrap_or_else(|problem| {
                    tracing::warn!(
                        problem = problem.type_uri(),
                        "an MCP confirmation shows IDs instead of names"
                    );
                    Vec::new()
                })
        };
        let summaries = found.into_iter().map(|s| (s.id.clone(), s)).collect();
        message(request.tool, own, &targets, &summaries)
    }

    /// Whether a call would still be let in after its person said yes, which may be minutes
    /// after the token, the membership and the approval were checked.
    async fn still_admitted(
        &self,
        context: &RequestContext<RoleServer>,
        request: Request<'_>,
        before: &Principal,
        asked_always: bool,
    ) -> Result<Decision, Problem> {
        let recheck = context
            .extensions
            .get::<http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<Recheck>())
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        let now = recheck.principal().await?;
        let covered = request
            .scopes
            .iter()
            .all(|scope| satisfies(now.scopes(), scope));
        // The tool runs as the caller it came in with, so that has to be who they still are.
        if now.membership_role() != before.membership_role() || !covered {
            return Ok(Decision::Refuse(
                Problem::core(CoreProblem::Forbidden).with_detail(format!(
                    "\"{}\" did not run, because your access changed while the question was \
                     open. Try again.",
                    request.tool.title
                )),
            ));
        }
        let (Some(household), Some(account), Some(client)) =
            (now.household_id(), now.account_id(), now.client_id())
        else {
            return Err(Problem::core(CoreProblem::Internal));
        };
        match self.approvals.lookup(household, account, client).await? {
            Some(approval) if covers(&approval, request) => {}
            Some(_) => return Ok(Decision::Unapproved),
            None => return Err(Problem::core(CoreProblem::Unauthenticated)),
        }
        // The question did not say what the module has a person confirm by now.
        let Request {
            tool, owner, args, ..
        } = request;
        if !asked_always && always_asks(tool, owner, args, request.target).await {
            return Ok(Decision::Refuse(
                Problem::core(CoreProblem::Conflict).with_detail(format!(
                    "\"{}\" did not run, because it would do more by now than the question \
                     said. Try again.",
                    tool.title
                )),
            ));
        }
        Ok(Decision::Run)
    }

    /// Gives a confirmation back after the tool refused the call and changed nothing, so
    /// the person need not be asked again. A failure is logged: the next try then asks.
    pub async fn release(&self, household: HouseholdId, nonce: Uuid) {
        if let Err(problem) = self.nonces.release(household, nonce).await {
            tracing::warn!(
                problem = problem.type_uri(),
                "an MCP confirmation was not released"
            );
        }
    }

    fn seal(&self, household: HouseholdId, state: &State) -> Result<String, Problem> {
        let plain = serde_json::to_vec(state).map_err(|error| Problem::internal(&error))?;
        self.sealer
            .derive(STATE_PURPOSE, household.uuid().as_bytes())
            .seal(&[], &plain)
            .map(|sealed| URL_SAFE_NO_PAD.encode(sealed))
            .map_err(|error| Problem::internal(&error))
    }

    fn open(&self, household: HouseholdId, state: &str) -> Option<State> {
        let sealed = URL_SAFE_NO_PAD.decode(state).ok()?;
        let plain = self
            .sealer
            .derive(STATE_PURPOSE, household.uuid().as_bytes())
            .open(&[], &sealed)
            .ok()?;
        serde_json::from_slice(&plain).ok()
    }
}
