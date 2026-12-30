use super::*;
use crate::{Store, chores::list};
use stube_sdk::PageRequest;

pub(super) async fn member(db: &TestDb, scope: &TxScope, role: &str) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("INSERT INTO core.accounts(id,kind,username,display_name,created_at) VALUES ($1,'person',$2,'Test',now())")
 .bind(id).bind(format!("u{}",id.simple())).execute(tx.conn()).await.unwrap();
    sqlx::query("INSERT INTO core.memberships(household_id,account_id,role,created_at) VALUES ($1,$2,$3,now())")
 .bind(scope.household()).bind(id).bind(role).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    id
}

/// Makes the private lists, which holds back every change of members until it is committed.
async fn visit(ctx: &ModuleCtx, who: &Principal) {
    let store = Store::open(ctx, who).await.unwrap();
    store.into_transaction().commit().await.unwrap();
}

pub(super) async fn bins(ctx: &ModuleCtx, scope: &TxScope, id: Uuid) -> GlobalId {
    let mut tx = ctx.begin(scope).await.unwrap();
    let key = Uuid::now_v7();
    sqlx::query("INSERT INTO chores(household_id,id,title,due_on,assignee) VALUES($1,$2,'Bins','2026-12-29',$3)")
 .bind(scope.household()).bind(key).bind(id).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    GlobalId::from_parts("tasks", "chore", key).unwrap()
}

#[tokio::test]
async fn chores_isolated_and_purged() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    for scope in [&a, &b] {
        bins(&ctx, scope, Uuid::now_v7()).await;
    }
    let mut tx = ctx.begin(&a).await.unwrap();
    let row:(bool,i64)=sqlx::query_as("SELECT relforcerowsecurity,(SELECT count(*) FROM chores) FROM pg_class WHERE oid='chores'::regclass").fetch_one(tx.conn()).await.unwrap();
    assert_eq!(row, (true, 1));
    default_purge(&mut tx, "tasks").await.unwrap();
    tx.commit().await.unwrap();
    for (scope, count) in [(&a, 0_i64), (&b, 1)] {
        let mut tx = ctx.begin(scope).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM chores")
                .fetch_one(tx.conn())
                .await
                .unwrap(),
            count
        );
    }
}

#[tokio::test]
async fn mixed_chore_resolution_hides_denials() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let local = bins(&ctx, &a, Uuid::now_v7()).await;
    let foreign = bins(&ctx, &b, Uuid::now_v7()).await;
    let missing = GlobalId::from_parts("tasks", "chore", Uuid::now_v7()).unwrap();
    let ids = [local.clone(), foreign, missing];
    let mut tx = ctx.begin(&a).await.unwrap();
    for role in [Role::Guest, Role::Member] {
        let objects = ids
            .iter()
            .map(|id| ObjectRef::new("tasks/chore", id.uuid()))
            .collect::<Vec<_>>();
        let allowed = ctx
            .authz()
            .unwrap()
            .check_batch(&mut tx, &shopper(&a, role), "view", &objects)
            .await
            .unwrap();
        assert_eq!(allowed, vec![role == Role::Member; 3]);
    }
    let found = crate::chores::Resolver
        .resolve(&ctx, &a, &ids)
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, local);
}

#[tokio::test]
async fn account_exports_omit_chores() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    bins(&ctx, &a, Uuid::now_v7()).await;
    let mut archive = Archive::default();
    Tasks::default()
        .export(
            &ctx,
            &a,
            ExportTarget::Account(AccountId::new()),
            &mut archive,
        )
        .await
        .unwrap();
    assert_eq!(archive.1, Vec::<u8>::new());
}

#[tokio::test]
async fn chore_export_hides_ineligible_assignee() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let id = bins(&ctx, &a, sam).await;
    bins(&ctx, &a, member(&db, &a, "guest").await).await;
    bins(&ctx, &b, Uuid::now_v7()).await;
    let mut archive = Archive::default();
    Tasks::default()
        .export(&ctx, &a, ExportTarget::Household, &mut archive)
        .await
        .unwrap();
    let rows: Vec<Value> = serde_json::from_slice(&archive.1).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        json!({"id":id.uuid(),"title":"Bins","due_on":"2026-12-29","assignee":sam,"ical": null, "frequency":"weekly","list_id":null})
    );
    assert_eq!(rows[1]["assignee"], Value::Null);
}

#[tokio::test]
async fn assign_current_editor_only() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let alex = AccountId::from_uuid(member(&db, &a, "member").await).unwrap();
    let alex = shopper(&a, Role::Member).with_account_id(alex);
    let sam = member(&db, &a, "member").await;
    let others = [
        member(&db, &a, "guest").await,
        member(&db, &b, "member").await,
        Uuid::now_v7(),
    ];
    let mut service = Store::open(&ctx, &alex).await.unwrap();
    for id in others {
        assert_eq!(
            service
                .add_chore(&ctx, "Bins", "2026-12-29", id)
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            400
        );
    }
    for (title, date) in [
        (" ", "2026-12-29"),
        ("Bins", "2026-02-29"),
        ("Bins", "0000-01-01"),
    ] {
        assert!(service.add_chore(&ctx, title, date, sam).await.is_err());
    }
    let chore = service
        .add_chore(&ctx, " Bins ", "2026-12-29", sam)
        .await
        .unwrap();
    service.into_transaction().commit().await.unwrap();
    assert_eq!(chore.title, "Bins");
    assert_eq!(chore.assignee, Some(AccountId::from_uuid(sam).unwrap()));
    assert_eq!(
        list(&ctx, &alex, &PageRequest::default())
            .await
            .unwrap()
            .items,
        [chore]
    );
}

#[tokio::test]
async fn guest_cannot_read_or_assign() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let guest = shopper(&a, Role::Guest);
    bins(&ctx, &a, Uuid::now_v7()).await;
    assert_eq!(
        Store::open(&ctx, &guest)
            .await
            .err()
            .unwrap()
            .status()
            .as_u16(),
        403
    );
    assert_eq!(
        list(&ctx, &guest, &PageRequest::default())
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        403
    );
}

#[tokio::test]
async fn complete_once_across_new_year() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let key = bins(&ctx, &a, sam).await.uuid();
    let caller = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(sam).unwrap());
    let mut service = Store::open(&ctx, &caller).await.unwrap();
    let updated = service
        .complete_chore(&ctx, key, "2026-12-29", false)
        .await
        .unwrap();
    assert_eq!(updated.due_on, "2027-01-05");
    assert_eq!(updated.assignee.unwrap().uuid(), sam);
    service.into_transaction().commit().await.unwrap();
    assert_eq!(
        list(&ctx, &caller, &PageRequest::default())
            .await
            .unwrap()
            .items,
        [updated]
    );
}

#[tokio::test]
async fn stale_completion_conflicts() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let key = bins(&ctx, &a, sam).await.uuid();
    let caller = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(sam).unwrap());
    visit(&ctx, &caller).await;
    let mut first = Store::open(&ctx, &caller).await.unwrap();
    let mut second = Store::open(&ctx, &caller).await.unwrap();
    first
        .complete_chore(&ctx, key, "2026-12-29", false)
        .await
        .unwrap();
    first.into_transaction().commit().await.unwrap();
    assert_eq!(
        second
            .complete_chore(&ctx, key, "2026-12-29", false)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        409
    );
    let last = second
        .add_chore(&ctx, "Last", "9999-12-31", sam)
        .await
        .unwrap();
    assert_eq!(
        second
            .complete_chore(&ctx, last.id, &last.due_on, false)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        400
    );
}

#[tokio::test]
async fn take_over_unassigned() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let alex = member(&db, &a, "member").await;
    let caller = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(alex).unwrap());
    let key = bins(&ctx, &a, sam).await.uuid();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1 AND household_id=$2")
        .bind(sam)
        .bind(a.household())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        list(&ctx, &caller, &PageRequest::default())
            .await
            .unwrap()
            .items[0]
            .assignee,
        None
    );
    let mut service = Store::open(&ctx, &caller).await.unwrap();
    assert_eq!(
        service
            .complete_chore(&ctx, key, "2026-12-29", false)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        409
    );
    let next = service
        .complete_chore(&ctx, key, "2026-12-29", true)
        .await
        .unwrap();
    assert_eq!(next.assignee.unwrap().uuid(), alex);
    assert_eq!(next.due_on, "2027-01-05");
}

#[tokio::test]
async fn guest_and_foreign_completion_denied() {
    let (db, a, b) = fixture().await;
    let ctx = context(&db);
    let key = bins(&ctx, &a, member(&db, &a, "owner").await).await.uuid();
    assert_eq!(
        Store::open(&ctx, &shopper(&a, Role::Guest))
            .await
            .err()
            .unwrap()
            .status()
            .as_u16(),
        403
    );
    let other = member(&db, &b, "member").await;
    let mut service = Store::open(
        &ctx,
        &shopper(&b, Role::Member).with_account_id(AccountId::from_uuid(other).unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(
        service
            .complete_chore(&ctx, key, "2026-12-29", false)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        404
    );
}

#[tokio::test]
async fn demoted_caller_cannot_complete_after_open() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let alex = member(&db, &a, "member").await;
    let caller = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(alex).unwrap());
    let key = bins(&ctx, &a, sam).await.uuid();
    visit(&ctx, &caller).await;
    let mut service = Store::open(&ctx, &caller).await.unwrap();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1 AND household_id=$2")
        .bind(alex)
        .bind(a.household())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for id in [key, Uuid::now_v7()] {
        assert_eq!(
            service
                .complete_chore(&ctx, id, "2026-12-29", false)
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            403
        );
    }
    service.into_transaction().commit().await.unwrap();
    let other = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(sam).unwrap());
    assert_eq!(
        list(&ctx, &other, &PageRequest::default())
            .await
            .unwrap()
            .items[0]
            .due_on,
        "2026-12-29"
    );
}

#[tokio::test]
async fn demoted_caller_cannot_edit_after_open() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let alex = member(&db, &a, "member").await;
    let caller = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(alex).unwrap());
    let key = bins(&ctx, &a, sam).await.uuid();
    visit(&ctx, &caller).await;
    let mut service = Store::open(&ctx, &caller).await.unwrap();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1 AND household_id=$2")
        .bind(alex)
        .bind(a.household())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let assignee = AccountId::from_uuid(sam).unwrap();
    for id in [key, Uuid::now_v7()] {
        assert_eq!(
            service
                .edit_chore(&ctx, id, "Glass", "2026-12-22", assignee, 0)
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            403
        );
    }
    service.into_transaction().commit().await.unwrap();
    let other = shopper(&a, Role::Member).with_account_id(assignee);
    let shown = &list(&ctx, &other, &PageRequest::default())
        .await
        .unwrap()
        .items[0];
    assert_eq!(
        (shown.title.as_str(), shown.due_on.as_str()),
        ("Bins", "2026-12-29")
    );
}

async fn demote(db: &TestDb, scope: &TxScope, id: Uuid) {
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE account_id=$1 AND household_id=$2")
        .bind(id)
        .bind(scope.household())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn demoted_caller_cannot_delete_or_restore_a_chore_after_open() {
    let (db, a, _) = fixture().await;
    let ctx = context(&db);
    let sam = member(&db, &a, "member").await;
    let alex = member(&db, &a, "member").await;
    let other = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(sam).unwrap());
    let caller = shopper(&a, Role::Member).with_account_id(AccountId::from_uuid(alex).unwrap());
    let kept = bins(&ctx, &a, sam).await.uuid();
    let gone = bins(&ctx, &a, sam).await.uuid();
    let mut service = Store::open(&ctx, &other).await.unwrap();
    let deletion = serde_json::json!(service.delete_chore(&ctx, gone, 0).await.unwrap());
    let deletion = deletion["deletion_id"].as_str().unwrap().parse().unwrap();
    service.into_transaction().commit().await.unwrap();
    let mut service = Store::open(&ctx, &caller).await.unwrap();
    demote(&db, &a, alex).await;
    for id in [kept, Uuid::now_v7()] {
        assert_eq!(
            service
                .delete_chore(&ctx, id, 0)
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            403
        );
    }
    let refused = service.restore(&ctx, deletion).await.unwrap_err();
    assert_eq!(refused.status().as_u16(), 403);
    drop(service);
    let shown = list(&ctx, &other, &PageRequest::default()).await.unwrap();
    assert_eq!(shown.items.iter().map(|c| c.id).collect::<Vec<_>>(), [kept]);
}
