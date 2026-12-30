use super::*;
use crate::{
    Place,
    birthdays::{tests::date, within},
};
use std::time::Duration;
use stube_sdk::DatedObjects;

const SOON: Duration = Duration::from_secs(5);

fn born(uid: &str, day: &str) -> String {
    let lines = format!("FN:{uid}\r\nBDAY:{day}\r\n");
    card(uid).replace("FN:Café\r\n", &lines)
}

async fn save(ctx: &ModuleCtx, who: &Principal, place: Place, uid: &str, more: &str) {
    let source = born(uid, "1987-04-12").replace("END:", &format!("{more}END:"));
    let mut books = Books::open(ctx, who, true).await.unwrap();
    let card = Card::parse(&source).unwrap();
    let href = format!("{uid}.vcf");
    books.create(place, &href, &card).await.unwrap();
    books.commit().await.unwrap();
}

async fn april(ctx: &ModuleCtx, who: &Principal, patience: Duration) -> Option<DatedObjects> {
    let april = date(2027, 4, 1)..date(2027, 5, 1);
    within(ctx, who, april, 100, patience).await.unwrap()
}

/// The names of the contacts whose birthday this person sees.
async fn seen(ctx: &ModuleCtx, who: &Principal) -> Vec<String> {
    let found = april(ctx, who, SOON).await.unwrap();
    assert!(!found.incomplete);
    let mut names: Vec<_> = found.items.into_iter().map(|item| item.title).collect();
    names.sort();
    names
}

/// The same person with other scopes or another role.
fn instead(who: &Principal, role: Role, scope: &str) -> Principal {
    let scopes = Scopes::from_iter([scope]);
    Principal::mint(PrincipalKind::User, Jti::new("other"), scopes)
        .with_account_id(who.account_id().unwrap())
        .with_household_id(who.household_id().unwrap())
        .with_membership_role(role)
}

#[tokio::test]
async fn birthdays_only_from_books_of_the_caller() {
    let (db, ctx, _, [anna, bert]) = exporting().await;
    let books = Books::open(&ctx, &anna, false).await.unwrap();
    let (shared, private) = (books.shared.unwrap(), books.private.unwrap());
    drop(books);
    let club = added(&ctx, &anna, "Club").await;
    save(&ctx, &anna, shared, "Shared", "").await;
    save(&ctx, &anna, private, "Private", "").await;
    save(&ctx, &anna, club, "Added", "").await;
    let group = "X-ADDRESSBOOKSERVER-KIND:group\r\n";
    save(&ctx, &anna, shared, "Group", group).await;
    let away = Households::new(db.db().clone()).create("Far").await;
    let stranger = joined(&db, away.unwrap().id).await;

    assert_eq!(seen(&ctx, &anna).await, ["Added", "Private", "Shared"]);
    assert_eq!(seen(&ctx, &bert).await, ["Shared"]);
    assert_eq!(seen(&ctx, &stranger).await.len(), 0);
    let reader = instead(&anna, Role::Member, "contacts:read");
    assert_eq!(seen(&ctx, &reader).await.len(), 3);
    // Nothing at all, and no error, for who may read the calendar only.
    let planner = instead(&anna, Role::Member, "calendar:read");
    assert_eq!(april(&ctx, &planner, SOON).await, None);
    let guest = user(anna.household_id().unwrap(), Role::Guest);
    assert_eq!(april(&ctx, &guest, SOON).await, None);

    // A deleted book, until it is restored.
    let id = club.id();
    let mut books = Books::open(&ctx, &anna, true).await.unwrap();
    let gone = crate::ADDED.delete(&ctx, &mut books.tx, &anna, id).await;
    gone.unwrap();
    books.commit().await.unwrap();
    assert_eq!(seen(&ctx, &anna).await, ["Private", "Shared"]);
    let mut books = Books::open(&ctx, &anna, true).await.unwrap();
    let back = crate::ADDED.restore(&ctx, &mut books.tx, &anna, id).await;
    back.unwrap();
    books.commit().await.unwrap();
    assert_eq!(seen(&ctx, &anna).await, ["Added", "Private", "Shared"]);
}

#[tokio::test]
async fn older_cards_get_their_birthday_without_a_new_etag() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    for n in 0..20 {
        put(
            &db,
            &ctx,
            h,
            &format!("{n}.vcf"),
            &born(&n.to_string(), "--04-12"),
        )
        .await;
    }
    put(&db, &ctx, h, "none.vcf", &card("none")).await;
    put(&db, &ctx, h, "odd.vcf", &card("odd")).await;
    sql(
        &db,
        &ctx,
        h,
        "UPDATE cards SET payload='no card' WHERE uid='odd'",
    )
    .await;
    // As a card is that was stored before each of these columns.
    sql(
        &db,
        &ctx,
        h,
        "UPDATE cards SET birthday=NULL,summary=NULL,id=NULL",
    )
    .await;
    let member = user(h, Role::Member);
    let revisions = async || {
        let mut books = Books::open(&ctx, &member, false).await.unwrap();
        let shared = books.shared().unwrap();
        books.listing(shared).await.unwrap()
    };
    let before = revisions().await;

    // A few with each request that has no time, and the answer says so.
    let first = april(&ctx, &member, Duration::ZERO).await.unwrap();
    assert!(first.incomplete);
    assert!((1..20).contains(&first.items.len()));
    let (one, two) = tokio::join!(seen(&ctx, &member), seen(&ctx, &member));
    assert_eq!((one.len(), two.len()), (20, 20));

    assert_eq!(revisions().await, before);
    let all = april(&ctx, &member, Duration::ZERO).await.unwrap();
    assert_eq!(all.items[0].since, None);
    let tags: Vec<_> = before.iter().map(|(_, tag)| tag.to_string()).collect();
    assert!(all.items.iter().all(|item| tags.contains(&item.etag)));
}
