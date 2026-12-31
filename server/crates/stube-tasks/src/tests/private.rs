use super::*;
use crate::{ADDED, PRIVATE, Store, deletions::Kind};
use std::collections::BTreeMap;

#[derive(Default)]
struct Files(BTreeMap<String, Vec<u8>>);

impl ExportSink for Files {
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>> {
        let bytes = self.0.entry(path.to_owned()).or_default();
        Box::pin(async move { Ok(FileWriter::new(bytes)) })
    }
}

async fn exported(ctx: &ModuleCtx, scope: &TxScope, target: ExportTarget) -> Vec<(String, String)> {
    let mut files = Files::default();
    Tasks::default()
        .export(ctx, scope, target, &mut files)
        .await
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    files.0.into_iter().map(|(k, v)| (k, text(v))).collect()
}

/// A member, with an item and a weekly task named after them in their private list.
async fn person(db: &TestDb, ctx: &ModuleCtx, scope: &TxScope, name: &str) -> Principal {
    let id = chores::member(db, scope, "member").await;
    let who = Principal::mint(
        PrincipalKind::User,
        Jti::new("test"),
        ["tasks:write"].into_iter().collect(),
    )
    .with_account_id(AccountId::from_uuid(id).unwrap())
    .with_household_id(scope.household())
    .with_membership_role(Role::Member);
    let mut store = Store::open(ctx, &who).await.unwrap();
    let list = store.private;
    store.add_item_to(name, list).await.unwrap();
    let day = "2026-12-29";
    store.add_chore_to(ctx, name, day, id, list).await.unwrap();
    // As if a phone had written both.
    sqlx::query(
        "INSERT INTO phone_tasks (household_id,list_id,href,uid,ical,item_id,chore_id,has_more,repeats)
         SELECT household_id,list_id,id || '.ics',id::text,'Note on ' || label,id,NULL,true,false
         FROM shopping_items WHERE list_id=$1
         UNION ALL SELECT household_id,list_id,id || '.ics',id::text,'Note on ' || title,NULL,id,true,false
         FROM chores WHERE list_id=$1",
    )
    .bind(list)
    .execute(store.tx.conn())
    .await
    .unwrap();
    store.into_transaction().commit().await.unwrap();
    who
}

#[tokio::test]
async fn household_export_says_private_is_left_out() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    person(&db, &ctx, &a, "Present").await;
    insert(&ctx, &a).await;
    let files = exported(&ctx, &a, ExportTarget::Household).await;
    let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
    let note = "tasks/private.txt";
    assert_eq!(
        names,
        [
            "tasks/chores.json",
            "tasks/lists.json",
            note,
            "tasks/shopping.json"
        ]
    );
    assert!(files[3].1.contains("Milk"));
    assert!(files.iter().all(|(_, text)| !text.contains("Present")));
    assert_eq!(files[1].1, "[]");
    // The same words where nobody has a private task.
    let empty = exported(&ctx, &b, ExportTarget::Household).await;
    assert_eq!(empty[2], files[2]);
}

#[tokio::test]
async fn account_export_holds_my_private_list() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let anna = person(&db, &ctx, &a, "Present").await;
    let bert = person(&db, &ctx, &a, "Practice").await;
    insert(&ctx, &a).await;
    for (who, own, other) in [
        (&anna, "Present", "Practice"),
        (&bert, "Practice", "Present"),
    ] {
        let account = who.account_id().unwrap();
        let files = exported(&ctx, &a, ExportTarget::Account(account)).await;
        let read = |at: usize| serde_json::from_str::<Value>(&files[at].1).unwrap();
        assert_eq!(files.len(), 3);
        let (weekly, lists, items) = (read(0), read(1), read(2));
        assert_eq!(weekly.as_array().unwrap().len(), 1);
        assert_eq!(weekly[0]["title"], own);
        assert_eq!(weekly[0]["assignee"], json!(account.uuid()));
        assert_eq!(items.as_array().unwrap().len(), 1);
        assert_eq!(items[0]["label"], own);
        for task in [&weekly[0], &items[0]] {
            assert_eq!(task["ical"], format!("Note on {own}"));
        }
        assert_eq!(lists.as_array().unwrap().len(), 1);
        assert_eq!(lists[0]["id"], items[0]["list_id"]);
        assert_eq!(lists[0]["name"], "Private");
        for hidden in [other, "Milk"] {
            assert!(files.iter().all(|(_, text)| !text.contains(hidden)));
        }
    }
    // An export that was asked for before its owner left.
    membership(
        &db,
        &a,
        &anna,
        "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2",
    )
    .await;
    let account = anna.account_id().unwrap();
    assert_eq!(exported(&ctx, &a, ExportTarget::Account(account)).await, []);
}

async fn membership(db: &TestDb, scope: &TxScope, who: &Principal, statement: &'static str) {
    let mut tx = db.db().instance_tx().await.unwrap();
    let query = sqlx::query(statement).bind(scope.household());
    let query = query.bind(who.account_id().unwrap());
    query.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn private_list_is_deleted_after_30_days() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let anna = person(&db, &ctx, &a, "Present").await;
    // What she deleted goes with the list, too.
    let mut store = Store::open(&ctx, &anna).await.unwrap();
    let list = store.private;
    let cake = store.add_item_to("Cake", list).await.unwrap().id;
    crate::deletions::delete(&ctx, &mut store, (Kind::Item, cake), 0)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
    person(&db, &ctx, &a, "Practice").await;
    insert(&ctx, &a).await;
    let ago = async |days: i32| {
        let mut tx = ctx.begin(&a).await.unwrap();
        let query =
            "UPDATE lists SET left_at=now()-make_interval(days=>$1) WHERE left_at IS NOT NULL";
        let done = sqlx::query(query).bind(days).execute(tx.conn()).await;
        tx.commit().await.unwrap();
        done.unwrap().rows_affected()
    };
    membership(
        &db,
        &a,
        &anna,
        "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2",
    )
    .await;
    // No event arrived: the job sees for itself who left, and the days begin then.
    PRIVATE.tidy(&ctx, &a).await.unwrap();
    assert_eq!(ago(29).await, 1);
    PRIVATE.tidy(&ctx, &a).await.unwrap();
    assert_eq!(ago(31).await, 1);
    PRIVATE.tidy(&ctx, &a).await.unwrap();
    assert_eq!(ago(31).await, 0);
    let mut tx = ctx.begin(&a).await.unwrap();
    let left: Vec<String> = sqlx::query_scalar(
        "SELECT label FROM shopping_items UNION ALL SELECT title FROM chores
         UNION ALL SELECT ical FROM phone_tasks ORDER BY 1",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let note = "Note on Practice";
    assert_eq!(left, ["Milk", note, note, "Practice", "Practice"]);
    let lists: i64 = sqlx::query_scalar("SELECT count(*) FROM lists WHERE account_id=$1")
        .bind(anna.account_id().unwrap())
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(lists, 0);
}

/// A list that this person added, with an item and a weekly task of its name.
async fn added(ctx: &ModuleCtx, who: &Principal, name: &str) -> Uuid {
    let mut store = Store::open(ctx, who).await.unwrap();
    let made = crate::lists::create(ctx, who, &mut store, name, Some("added")).await;
    let id = made.unwrap().id;
    store.into_transaction().commit().await.unwrap();
    let mut store = Store::open(ctx, who).await.unwrap();
    let me = who.account_id().unwrap().uuid();
    store.add_item_to(name, Some(id)).await.unwrap();
    let chore = store.add_chore_to(ctx, name, "2026-12-29", me, Some(id));
    chore.await.unwrap();
    store.into_transaction().commit().await.unwrap();
    id
}

#[tokio::test]
async fn exports_hold_added_lists_only_for_their_owner() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let anna = person(&db, &ctx, &a, "Present").await;
    let bert = person(&db, &ctx, &a, "Practice").await;
    let before = exported(&ctx, &a, ExportTarget::Household).await;
    let garden = added(&ctx, &anna, "Garden").await;
    let old = added(&ctx, &anna, "Old").await;
    let mut store = Store::open(&ctx, &anna).await.unwrap();
    crate::lists::delete(&ctx, &anna, &mut store, old, 0)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
    // The same words and nothing more, whether or not anyone has a list of their own.
    assert_eq!(exported(&ctx, &a, ExportTarget::Household).await, before);
    let account = ExportTarget::Account(bert.account_id().unwrap());
    let theirs = exported(&ctx, &a, account).await;
    assert!(theirs.iter().all(|(_, text)| !text.contains("Garden")));
    let account = ExportTarget::Account(anna.account_id().unwrap());
    let files = exported(&ctx, &a, account).await;
    assert_eq!(files.len(), 3);
    for (_, text) in &files {
        let rows: Vec<Value> = serde_json::from_str(text).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(text.contains(&garden.to_string()) && !text.contains("Old"));
    }
}

/// That each member has a share by name does not count: who joins later would not see the list.
#[tokio::test]
async fn household_export_holds_only_what_everyone_sees() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let anna = person(&db, &ctx, &a, "Present").await;
    let bert = person(&db, &ctx, &a, "Practice").await;
    let before = exported(&ctx, &a, ExportTarget::Household).await;
    let garden = added(&ctx, &anna, "Garden").await;
    let club = added(&ctx, &anna, "Club").await;
    let share = async |list: Uuid, subject: SubjectRef| {
        let mut tx = ctx.begin(&a).await.unwrap();
        let key = TupleKey::new(ADDED.object(list), "viewer", subject);
        let authz = ctx.authz().unwrap();
        let writes = [TupleWrite::permanent(key)];
        authz.write_scoped(&mut tx, &a, &writes, &[]).await.unwrap();
        tx.commit().await.unwrap();
    };
    let ben = bert.account_id().unwrap().uuid();
    share(club, SubjectRef::new("core/account", ben)).await;
    assert_eq!(exported(&ctx, &a, ExportTarget::Household).await, before);
    let everyone = SubjectRef::new("core/household", a.household().uuid());
    share(garden, everyone.with_relation("edit")).await;
    let files = exported(&ctx, &a, ExportTarget::Household).await;
    let holds: Vec<_> = files
        .iter()
        .map(|(_, text)| text.contains("Garden"))
        .collect();
    // The weekly task, the list and the item, and the note as before.
    assert_eq!(holds, [true, true, false, true]);
    assert_eq!(files[2], before[2]);
    assert!(files.iter().all(|(_, text)| !text.contains("Club")));
}

#[tokio::test]
async fn deleted_added_list_is_gone_after_30_days() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let anna = person(&db, &ctx, &a, "Present").await;
    let garden = added(&ctx, &anna, "Garden").await;
    let mut store = Store::open(&ctx, &anna).await.unwrap();
    crate::lists::delete(&ctx, &anna, &mut store, garden, 0)
        .await
        .unwrap();
    store.into_transaction().commit().await.unwrap();
    for (days, left) in [(29, 2), (31, 1)] {
        let mut tx = ctx.begin(&a).await.unwrap();
        let ago = "UPDATE lists SET deleted_at=now()-make_interval(days=>$1) WHERE added";
        let done = sqlx::query(ago).bind(days).execute(tx.conn()).await;
        done.unwrap();
        tx.commit().await.unwrap();
        ADDED.tidy(&ctx, &a).await.unwrap();
        let mut tx = ctx.begin(&a).await.unwrap();
        for count in [
            "SELECT count(*) FROM shopping_items",
            "SELECT count(*) FROM chores",
        ] {
            let found: i64 = sqlx::query_scalar(count)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            assert_eq!(found, left, "{days} days: {count}");
        }
    }
}
