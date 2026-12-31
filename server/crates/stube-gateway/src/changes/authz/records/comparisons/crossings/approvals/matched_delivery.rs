//! Membership removal in both commit orders around matched enqueue delivery.
use stube_sdk::events::{EventId, RecordMatch};
use stube_sdk::jobs::{JobError, Jobs};
use uuid::Uuid;

use super::super::{Fixture, PANTRY, edit, released, wait_until_blocked};
use super::handoff::{KIND, delivery, request, service};
use super::{REQUIRED, approval, approval_id, approval_row, confirm_with, ready, scoped};

struct Setup {
    fixture: Fixture,
    event: EventId,
    approval: Uuid,
    matched: RecordMatch,
    rule: String,
}

async fn setup() -> Setup {
    let fixture = ready().await;
    let actor = scoped(&fixture.house.bob, REQUIRED);
    let spec = approval(&fixture, 1);
    confirm_with(&fixture, &actor, &spec, REQUIRED)
        .await
        .unwrap();
    let saved = approval_row(&fixture).await.unwrap();
    let approval = approval_id(&saved);
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    assert_eq!(fixture.patch(row, 1, edit(stock, "2")).await, 2);
    let receipts = fixture.receipts().await;
    assert_eq!(receipts.len(), 1);
    let event = EventId::from_uuid(receipts[0].3).unwrap();
    let origin = (fixture.house.home, event.uuid(), PANTRY, Some(approval));
    let matched =
        RecordMatch::mint_with_origin(fixture.binding, 1, fixture.source.row.clone(), 2, origin);
    Setup {
        fixture,
        event,
        approval,
        matched,
        rule: spec.rule.to_string(),
    }
}

async fn counts(fixture: &Fixture) -> (i64, i64) {
    let mut tx = fixture.house.tx().await;
    let sql = "SELECT (SELECT count(*) FROM core.jobs \
                       WHERE household_id = $1 AND kind = $2), \
                      (SELECT count(*) FROM core.record_executions \
                       WHERE household_id = $1)";
    let rows = sqlx::query_as(sql)
        .bind(fixture.house.home.uuid())
        .bind(KIND)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn execution_for(fixture: &Fixture, job: Uuid) -> (String, Uuid, Uuid) {
    let mut tx = fixture.house.tx().await;
    let sql = "SELECT rule, approval_id, event_id FROM core.record_executions \
               WHERE household_id = $1 AND job_id = $2";
    let rows = sqlx::query_as(sql)
        .bind(fixture.house.home.uuid())
        .bind(job)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn remove_membership(fixture: &Fixture) -> u64 {
    let bob = fixture.house.bob.account_id().unwrap();
    let mut tx = fixture.house.db.db().instance_tx().await.unwrap();
    let sql = "DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2";
    let removed = sqlx::query(sql)
        .bind(fixture.house.home.uuid())
        .bind(bob.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    removed.rows_affected()
}

#[tokio::test]
async fn membership_removal_before_matched_enqueue_denies() {
    let setup = setup().await;
    let jobs = service();
    let mut blocker = setup.fixture.house.db.db().instance_tx().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(blocker.conn())
        .await
        .unwrap();
    let bob = setup.fixture.house.bob.account_id().unwrap();
    let sql = "DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2";
    let removed = sqlx::query(sql)
        .bind(setup.fixture.house.home.uuid())
        .bind(bob.uuid())
        .execute(blocker.conn())
        .await
        .unwrap();
    assert_eq!(removed.rows_affected(), 1);

    let fixture = setup.fixture.clone();
    let event = setup.event;
    let matched = setup.matched.clone();
    let pending = tokio::spawn(async move {
        let mut delivery = delivery(&fixture, event, matched.clone()).await;
        match jobs
            .enqueue_matched(&mut delivery, &matched, request(Uuid::now_v7()))
            .await
        {
            Ok(_) => {
                delivery.into_household().unwrap().commit().await.unwrap();
                Ok(())
            }
            Err(error) => {
                delivery.into_household().unwrap().rollback().await.unwrap();
                Err(error)
            }
        }
    });
    wait_until_blocked(blocker.conn(), pid, 1).await;
    blocker.commit().await.unwrap();
    let outcome = released(pending).await;
    assert_eq!(
        outcome,
        Err(JobError::Forbidden),
        "removed member's approval enqueued a job"
    );
    assert_eq!(counts(&setup.fixture).await, (0, 0));
    assert!(approval_row(&setup.fixture).await.is_none());
}

#[tokio::test]
async fn matched_enqueue_before_membership_removal_commits_job() {
    let setup = setup().await;
    let jobs = service();
    let mut delivery = delivery(&setup.fixture, setup.event, setup.matched.clone()).await;
    let job = jobs
        .enqueue_matched(&mut delivery, &setup.matched, request(Uuid::now_v7()))
        .await
        .unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(delivery.conn())
        .await
        .unwrap();
    let fixture = setup.fixture.clone();
    let removal = tokio::spawn(async move { remove_membership(&fixture).await });
    wait_until_blocked(delivery.conn(), pid, 1).await;
    delivery.into_household().unwrap().commit().await.unwrap();
    assert_eq!(released(removal).await, 1);
    assert!(approval_row(&setup.fixture).await.is_none());
    assert_eq!(counts(&setup.fixture).await, (1, 1));
    let (rule, approval, event) = execution_for(&setup.fixture, job.uuid()).await;
    assert_eq!(rule, setup.rule);
    assert_eq!(approval, setup.approval);
    assert_eq!(event, setup.event.uuid());
}
