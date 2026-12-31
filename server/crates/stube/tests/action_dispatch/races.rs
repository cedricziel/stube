//! Every way to end the approval, in both commit orders.

use std::sync::Arc;

use stube_sdk::Role;
use stube_sdk::actions::ActionError;
use stube_sdk::db::sqlx;
use stube_sdk::records::Records as _;
use tokio::task::JoinHandle;

use super::setup::{Case, PATIENCE};
use super::{LABEL, accounts};
use crate::fixture::{begin, pid, wait_until_blocked};

const CONSUMER: &str = "pantry.stock";

#[derive(Debug, Clone, Copy)]
enum End {
    Membership,
    Grant,
    Rebind,
    Disable,
    Source,
    Module(&'static str),
}

const ENDS: [End; 8] = [
    End::Membership,
    End::Grant,
    End::Rebind,
    End::Disable,
    End::Source,
    End::Module("tables"),
    End::Module("pantry"),
    End::Module("tasks"),
];

fn end(case: &Arc<Case>, how: End) -> JoinHandle<()> {
    let case = Arc::clone(case);
    tokio::spawn(async move {
        let table = case.source.collection.uuid();
        let account = case.member.account_id().unwrap();
        let (records, binding) = (&case.records, case.binding);
        match how {
            End::Membership => accounts(&case)
                .remove_member(case.f.home, case.owner.account_id().unwrap(), account)
                .await
                .unwrap(),
            End::Grant => {
                let revision = case.table_revision;
                records
                    .grant(&case.owner, None, table, revision, account, None)
                    .await
                    .unwrap();
            }
            End::Rebind => records
                .bind_comparison(&case.member, &case.source, binding, 2, CONSUMER)
                .await
                .unwrap(),
            End::Disable => records
                .disable_comparison(&case.member, binding, 1, CONSUMER)
                .await
                .unwrap(),
            End::Source => {
                let row = case.source.row.uuid();
                let deleted = records.delete(&case.owner, None, table, row, 2).await;
                deleted.unwrap();
            }
            End::Module(module) => {
                let mut tx = begin(&case.f, case.f.home).await;
                lock_module(&mut tx, module).await;
                turn_off(&mut tx, module).await;
                tx.commit().await.unwrap();
            }
        }
    })
}

async fn lock_module(tx: &mut stube_sdk::HouseholdTx, module: &str) {
    let name = stube_sdk::scope::module_lock_name(tx.household(), module);
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
}

async fn turn_off(tx: &mut stube_sdk::HouseholdTx, module: &str) {
    let household = tx.household();
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, $2, false) \
         ON CONFLICT (household_id, module_id) DO UPDATE SET enabled = false",
    )
    .bind(household)
    .bind(module)
    .execute(tx.conn())
    .await
    .unwrap();
}

async fn ended(task: JoinHandle<()>) {
    let ended = tokio::time::timeout(PATIENCE, task).await;
    ended.unwrap().unwrap();
}

/// Starts ending the approval and stops that change after its first locks, so it is ahead
/// of the action but not committed. Returns the guard that holds it and how many wait.
async fn begin_ending(case: &Arc<Case>, how: End) -> stube_sdk::HouseholdTx {
    let mut guard = begin(&case.f, case.f.home).await;
    let member = case.member.account_id().unwrap();
    // What each change writes last among the rows an action depends on.
    let (sql, id) = match how {
        End::Membership => (
            "SELECT 1 FROM core.record_approvals WHERE creator_id = $1 FOR UPDATE",
            member.uuid(),
        ),
        End::Grant => (
            "SELECT 1 FROM core.authz_tuples WHERE subject_id = $1 \
               AND object_type = 'tables/collection' AND relation = 'reader' FOR UPDATE",
            member.uuid(),
        ),
        End::Rebind | End::Disable | End::Source => (
            "SELECT 1 FROM core.record_comparisons WHERE binding_id = $1 FOR UPDATE",
            case.binding,
        ),
        End::Module(module) => {
            lock_module(&mut guard, module).await;
            turn_off(&mut guard, module).await;
            return guard;
        }
    };
    let held = sqlx::query(sql).bind(id).execute(guard.conn()).await;
    assert_eq!(held.unwrap().rows_affected(), 1, "{how:?}");
    guard
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoked_before_write_blocks_dispatch() {
    for how in ENDS {
        let case = Arc::new(Case::new().await);
        let job = case.enqueue("{}").await;
        let mut guard = begin_ending(&case, how).await;
        let pid = pid(guard.conn()).await;
        let ending = if let End::Module(_) = how {
            None
        } else {
            let ending = end(&case, how);
            wait_until_blocked(guard.conn(), pid, 1).await;
            Some(ending)
        };
        case.release(job).await;
        let ahead = usize::from(ending.is_some());
        wait_until_blocked(guard.conn(), pid, ahead + 1).await;
        guard.commit().await.unwrap();
        if let Some(ending) = ending {
            ended(ending).await;
        }
        assert_eq!(case.answer().await, Err(ActionError::Stopped), "{how:?}");
        case.nothing_written().await;
        case.job_reaches(job, "dead").await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dispatch_before_revocation_commits_the_action() {
    for how in ENDS {
        let case = Arc::new(Case::new().await);
        let job = case.enqueue("{}").await;
        let key = case.key().await;
        let (mut guard, pid) = case.stop_before_write().await;
        case.release(job).await;
        wait_until_blocked(guard.conn(), pid, 1).await;
        let ending = end(&case, how);
        wait_until_blocked(guard.conn(), pid, 2).await;
        case.nothing_written().await;
        guard.commit().await.unwrap();
        assert_eq!(case.answer().await, Ok(()), "{how:?}");
        ended(ending).await;
        let once = (vec![LABEL.to_owned()], vec![key]);
        assert_eq!(case.written().await, once, "{how:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grant_that_lapses_while_the_dispatch_waits_stops_the_action() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    let mut tx = begin(&case.f, case.f.home).await;
    sqlx::query(
        "UPDATE core.authz_tuples SET expires_at = clock_timestamp() + interval '4 seconds' \
         WHERE id = (SELECT tuple_id FROM core.record_approvals WHERE binding_id = $1)",
    )
    .bind(case.binding)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The approval row is the last lock before the clock is read.
    let mut guard = begin(&case.f, case.f.home).await;
    sqlx::query("SELECT 1 FROM core.record_approvals WHERE binding_id = $1 FOR UPDATE")
        .bind(case.binding)
        .execute(guard.conn())
        .await
        .unwrap();
    let pid = pid(guard.conn()).await;
    case.release(job).await;
    wait_until_blocked(guard.conn(), pid, 1).await;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.nothing_written().await;
}

/// Makes the member a guest, who may not add to a household list.
fn demote(case: &Arc<Case>) -> JoinHandle<()> {
    let case = Arc::clone(case);
    tokio::spawn(async move {
        let [owner, member] = [&case.owner, &case.member].map(|who| who.account_id().unwrap());
        accounts(&case)
            .change_role(case.f.home, owner, member, Role::Guest)
            .await
            .unwrap();
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn action_keeps_the_role_it_locked_while_a_change_waits() {
    let case = Arc::new(Case::new().await);
    let job = case.enqueue("{}").await;
    let key = case.key().await;
    let (mut guard, pid) = case.stop_before_write().await;
    case.release(job).await;
    wait_until_blocked(guard.conn(), pid, 1).await;
    let demoted = demote(&case);
    wait_until_blocked(guard.conn(), pid, 2).await;
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Ok(()));
    ended(demoted).await;
    assert_eq!(case.written().await, (vec![LABEL.to_owned()], vec![key]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn action_that_waits_for_a_role_change_runs_with_the_new_role() {
    let case = Arc::new(Case::new().await);
    let job = case.enqueue("{}").await;
    // The change moves this revision right after it updated the membership.
    let mut guard = case.f.db().instance_tx().await.unwrap();
    sqlx::query("SELECT 1 FROM core.authz_revisions WHERE household_id = $1 FOR UPDATE")
        .bind(case.f.home)
        .execute(guard.conn())
        .await
        .unwrap();
    let pid = pid(guard.conn()).await;
    let demoted = demote(&case);
    wait_until_blocked(guard.conn(), pid, 1).await;
    case.release(job).await;
    wait_until_blocked(guard.conn(), pid, 2).await;
    guard.commit().await.unwrap();
    ended(demoted).await;
    assert_eq!(case.answer().await, Err(ActionError::Forbidden));
    case.nothing_written().await;
}
