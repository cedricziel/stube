//! A change that waits is checked against the access that applies when it is saved.
use super::*;
use crate::{ADDED, Store, store::Hold};
use axum::{Extension, Router, body::Body};
use std::time::Duration;
use stube_sdk::{
    HouseholdTx, RouteSpec,
    authz::{SubjectRef, TupleKey, TupleWrite},
    mcp::{ToolCallCtx, ToolReplay},
};
use tower::ServiceExt as _;

const TODO: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Phone//EN\r\nBEGIN:VTODO\r\nUID:new\r\nSUMMARY:Rope\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

struct Call(Principal, TxScope);

impl ToolCallCtx for Call {
    fn principal(&self) -> &Principal {
        &self.0
    }
    fn scope(&self) -> &TxScope {
        &self.1
    }
    fn replay(&self) -> Option<&ToolReplay> {
        None
    }
    fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn call(who: &Principal) -> Call {
    Call(who.clone(), TxScope::from_principal(who).unwrap())
}

/// Two members who have used Tasks before.
async fn members(db: &TestDb, ctx: &ModuleCtx, home: &TxScope) -> [Principal; 2] {
    let mut people = Vec::new();
    for _ in 0..2 {
        let id = AccountId::from_uuid(chores::member(db, home, "member").await).unwrap();
        let who = shopper(home, Role::Member).with_account_id(id);
        let store = Store::open(ctx, &who).await.unwrap();
        store.into_transaction().commit().await.unwrap();
        people.push(who);
    }
    people.try_into().unwrap()
}

async fn club(ctx: &ModuleCtx, owner: &Principal) -> Uuid {
    let mut store = Store::holding(ctx, owner, Hold::Alone).await.unwrap();
    let made = crate::lists::create(ctx, owner, &mut store, "Club", Some("added")).await;
    let id = made.unwrap().id;
    store.into_transaction().commit().await.unwrap();
    id
}

/// Waits until this many statements of the database wait for a lock.
pub(super) async fn waiting(db: &TestDb, many: i64) {
    loop {
        let mut tx = db.db().instance_tx().await.unwrap();
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT l.pid) FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid
             WHERE NOT l.granted AND a.datname=current_database()",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        if waiting >= many {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub(super) async fn in_time<T>(work: impl Future<Output = T>) -> T {
    let done = tokio::time::timeout(Duration::from_secs(20), work).await;
    done.expect("requests wait for each other")
}

fn share(list: Uuid, role: &str, who: &Principal) -> TupleKey {
    let who = SubjectRef::new("core/account", who.account_id().unwrap().uuid());
    TupleKey::new(ADDED.object(list), role, who)
}

/// Adds the first shares and ends the second ones, up to the commit.
async fn shares(
    ctx: &ModuleCtx,
    home: &TxScope,
    (add, end): (&[TupleKey], &[TupleKey]),
) -> HouseholdTx {
    let scope = TxScope::for_job(home.household(), "tasks.added");
    let add: Vec<_> = add.iter().cloned().map(TupleWrite::permanent).collect();
    let mut tx = ctx.begin(&scope).await.unwrap();
    let authz = ctx.authz().unwrap();
    let done = authz.write_scoped(&mut tx, &scope, &add, end).await;
    done.unwrap();
    tx
}

/// How a request comes in.
#[derive(Debug, Clone, Copy)]
enum Way {
    Rest,
    Assistant,
    Phone,
}

const WAYS: [Way; 3] = [Way::Rest, Way::Assistant, Way::Phone];

/// Saves a new task in this way, and gets this status.
async fn save(ctx: &ModuleCtx, who: &Principal, list: Uuid, way: Way) -> u16 {
    let input = json!({"list_id": list, "label": "Rope"});
    let mut router = Router::new();
    let request = match way {
        Way::Assistant => {
            let answer = crate::api::call(ctx, &call(who), "add_item", input).await;
            return answer.map_or_else(|error| error.status().as_u16(), |_| 201);
        }
        Way::Rest => {
            let offered = shopping_action::tasks_contributions();
            let mut all = offered.get::<RouteSpec>().map(|(_, route)| route);
            let add = all.find(|route| route.path == "/shopping" && route.method == "POST");
            let add = add.unwrap();
            router = router.route(add.path, add.handler.clone());
            http::Request::post(add.path)
                .header("content-type", "application/json")
                .body(Body::from(input.to_string()))
        }
        Way::Phone => {
            for spec in crate::dav::routes() {
                router = router.route(spec.path, spec.handler);
            }
            http::Request::put(format!("/dav/tasks/{list}/new.ics"))
                .header("content-type", "text/calendar")
                .header("if-none-match", "*")
                .body(Body::from(TODO))
        }
    };
    let router = router.layer(Extension(who.clone())).with_state(ctx.clone());
    let answer = router.oneshot(request.unwrap()).await.unwrap();
    answer.status().as_u16()
}

async fn tasks(ctx: &ModuleCtx, home: &TxScope, list: Uuid) -> i64 {
    let mut tx = ctx.begin(home).await.unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM shopping_items WHERE list_id=$1");
    let count = count.bind(list).fetch_one(tx.conn()).await;
    count.unwrap()
}

#[tokio::test]
async fn waiting_request_gets_the_access_of_now() {
    const LEAVE: &str = "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2";
    const GUEST: &str =
        "UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2";
    for (change, status) in [("ended", 404), ("lowered", 403), (GUEST, 403), (LEAVE, 401)] {
        for way in WAYS {
            let (db, home, _) = fixture().await;
            let ctx = context(&db);
            let [anna, bert] = members(&db, &ctx, &home).await;
            let club = club(&ctx, &anna).await;
            let [edits, views] = ["editor", "viewer"].map(|role| [share(club, role, &bert)]);
            let before = shares(&ctx, &home, (&edits, &[])).await;
            before.commit().await.unwrap();
            let mut members = db.db().instance_tx().await.unwrap();
            let sharing = match change {
                "ended" => Some(shares(&ctx, &home, (&[], &edits)).await),
                "lowered" => Some(shares(&ctx, &home, (&views, &edits)).await),
                statement => {
                    let done = sqlx::query(statement)
                        .bind(home.household())
                        .bind(bert.account_id().unwrap());
                    done.execute(members.conn()).await.unwrap();
                    None
                }
            };
            let (answer, ()) = in_time(Box::pin(async {
                tokio::join!(save(&ctx, &bert, club, way), async {
                    waiting(&db, 1).await;
                    if let Some(sharing) = sharing {
                        sharing.commit().await.unwrap();
                    }
                    members.commit().await.unwrap();
                })
            }))
            .await;
            assert_eq!(answer, status, "{change} {way:?}");
            assert_eq!(tasks(&ctx, &home, club).await, 0);
        }
    }
}

/// The owner ends the share while something is being saved. It waits for that, so nothing is
/// saved after the share has ended.
#[tokio::test]
async fn nothing_is_saved_after_a_share_ended() {
    let (db, home, _) = fixture().await;
    let ctx = context(&db);
    let [anna, bert] = members(&db, &ctx, &home).await;
    let club = club(&ctx, &anna).await;
    let edits = [share(club, "editor", &bert)];
    let before = shares(&ctx, &home, (&edits, &[])).await;
    before.commit().await.unwrap();
    let mut saving = Store::holding(&ctx, &bert, Hold::Together).await.unwrap();
    let ended = async {
        let sharing = shares(&ctx, &home, (&[], &edits)).await;
        sharing.commit().await.unwrap();
        tasks(&ctx, &home, club).await
    };
    let (then, ()) = in_time(Box::pin(async {
        tokio::join!(ended, async {
            let limit = Duration::from_secs(2);
            let _ = tokio::time::timeout(limit, waiting(&db, 1)).await;
            saving.add_item_to("Rope", Some(club)).await.unwrap();
            saving.into_transaction().commit().await.unwrap();
        })
    }))
    .await;
    assert_eq!((then, tasks(&ctx, &home, club).await), (1, 1));
}

/// Two people save at the same time, while neither has finished.
#[tokio::test]
async fn people_who_save_do_not_wait_for_each_other() {
    let (db, home, _) = fixture().await;
    let ctx = context(&db);
    let [anna, bert] = members(&db, &ctx, &home).await;
    let lists = [club(&ctx, &anna).await, club(&ctx, &bert).await];
    let saving = Store::holding(&ctx, &anna, Hold::Together).await.unwrap();
    for way in WAYS {
        assert_eq!(in_time(save(&ctx, &bert, lists[1], way)).await, 201);
    }
    saving.into_transaction().commit().await.unwrap();
}

/// Each of these changes access itself, so it holds access alone from the start.
#[tokio::test]
async fn two_that_change_access_at_once_both_succeed() {
    let (db, home, _) = fixture().await;
    let ctx = context(&db);
    let [anna, bert] = members(&db, &ctx, &home).await;
    let mut lists = [club(&ctx, &anna).await, club(&ctx, &bert).await].map(|id| json!(id));
    let people = [call(&anna), call(&bert)];
    let ask = |who, action, input| crate::api::call(&ctx, who, action, input);
    for round in 0..5 {
        let create = json!({"name": format!("New {round}"), "kind": "added"});
        let gone = |at: usize| json!({"id": lists[at], "revision": 0});
        let done = in_time(Box::pin(async {
            tokio::join!(
                ask(&people[0], "create_list", create.clone()),
                ask(&people[1], "create_list", create.clone()),
                ask(&people[0], "delete_list", gone(0)),
                ask(&people[1], "delete_list", gone(1)),
            )
        }))
        .await;
        for deleted in [done.2, done.3] {
            deleted.unwrap();
        }
        lists = [done.0, done.1].map(|made| made.unwrap()["id"].clone());
    }
}

/// Two people take over the same list at the same time. One of them gets it.
#[tokio::test]
async fn one_of_two_who_take_over_at_once_owns_the_list() {
    let (db, home, _) = fixture().await;
    let ctx = context(&db);
    let [anna, _] = members(&db, &ctx, &home).await;
    let [bert, carl] = members(&db, &ctx, &home).await;
    let people = [call(&bert), call(&carl)];
    for _ in 0..5 {
        let club = club(&ctx, &anna).await;
        let edits = [&bert, &carl].map(|who| share(club, "editor", who));
        let owns = [share(club, "owner", &anna)];
        let mut gone = shares(&ctx, &home, (&edits, &owns)).await;
        let left = sqlx::query("UPDATE lists SET account_id=NULL WHERE id=$1").bind(club);
        left.execute(gone.conn()).await.unwrap();
        gone.commit().await.unwrap();
        let take = |who| crate::api::call(&ctx, who, "take_over_list", json!({"id": club}));
        let (one, other) = in_time(Box::pin(async {
            tokio::join!(take(&people[0]), take(&people[1]))
        }))
        .await;
        let mut answers = [one, other].map(|answer| match answer {
            Ok(_) => 200,
            Err(problem) => problem.status().as_u16(),
        });
        answers.sort_unstable();
        assert_eq!(answers, [200, 409]);
    }
}
