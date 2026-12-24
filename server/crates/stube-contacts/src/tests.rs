use super::Card;

const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:shop\r\nFN:Café\r\nN:Shop;;;;\r\nitem1.TEL;TYPE=WORK:+15550100\r\nX-NOTE:unchanged\r\n text\r\nEND:VCARD\r\n";

#[test]
fn selected_card_round_trip() {
    let card = Card::parse(CARD).unwrap_or_else(|| unreachable!());
    assert_eq!(card.uid(), "shop");
    assert_eq!(card.source(), CARD);
    let folded = CARD.replace("UID:shop", "uid:sh\r\n op");
    assert_eq!(
        Card::parse(&folded).map(|c| c.uid().to_owned()),
        Some("shop".into())
    );
}

#[test]
fn reject_ambiguous_import() {
    for invalid in [
        CARD.repeat(2),
        CARD.replace("UID:shop", r#"UID;X-SOURCE="urn:example:shop"#),
        CARD.replace("FN:", "BEGIN:VCARD\r\nFN:"),
        CARD.replace("FN:", "item.BEGIN:VCARD\r\nFN:"),
        CARD.replace("UID:shop", "UID:a\r\nUID:b"),
        CARD.replace("UID:shop", "UID: "),
        CARD.replace("FN:Café", "NOTE:other"),
        CARD.replace("N:Shop;;;;", "NOTE:other"),
        CARD.replace("3.0", "4.0"),
        CARD.replace("shop", "x\rprivate"),
        CARD.replace("shop", "x\0"),
        CARD.replace("unchanged", &"x".repeat(65536)),
    ] {
        assert!(Card::parse(&invalid).is_none());
    }
}

#[test]
fn quoted_parameter_does_not_change_identity() {
    let source = CARD.replace("UID:shop", r#"UID;X-SOURCE="urn:example":shop"#);
    assert_eq!(Card::parse(&source).as_ref().map(Card::uid), Some("shop"));
}

use super::{Book, Contacts};
use std::sync::Arc;
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    AccountId, Capability, HouseholdId, Module, ModuleCtx, Principal, PrincipalKind, SharedMetrics,
    authz::Authz,
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    principal::{Jti, Role, Scopes},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};

async fn setup() -> (TestDb, ModuleCtx) {
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module("contacts", Contacts.migrations()),
        ],
    )
    .await
    .unwrap();
    let schema = stube_authz::schema::compile(
        stube_authz::builtins::builtins()
            .iter()
            .map(|def| ("core", def)),
    )
    .unwrap();
    let ctx = ModuleCtxBuilder::new(
        &Contacts.manifest(),
        Default::default(),
        ModuleMetrics::new("contacts", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.db().clone(), "contacts").unwrap(),
    ))
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .unwrap();
    (db, ctx)
}

fn user(household: HouseholdId, role: Role) -> Principal {
    Principal::mint(PrincipalKind::User, Jti::new("phone"), Scopes::default())
        .with_account_id(AccountId::new())
        .with_household_id(household)
        .with_membership_role(role)
}

#[tokio::test]
async fn guest_cannot_open_book() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let denied = Book::open(&ctx, &user(h, Role::Guest)).await.unwrap_err();
    assert_eq!(denied.status().as_u16(), 403);
}

#[tokio::test]
async fn household_card_isolation() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    for name in ["North", "South"] {
        let h = homes.create(name).await.unwrap().id;
        let mut book = Book::open(&ctx, &user(h, Role::Member)).await.unwrap();
        assert!(book.get("shop.vcf").await.unwrap().is_none());
        let tag = book
            .create("shop.vcf", &Card::parse(CARD).unwrap())
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM cards")
            .fetch_one(book.0.conn())
            .await
            .unwrap();
        assert_eq!(count, 1);
        let card = book.get("shop.vcf").await.unwrap().unwrap();
        assert_eq!(card, (tag, CARD.to_owned()));
        book.commit().await.unwrap();
    }
}

#[tokio::test]
async fn stale_phone_cannot_overwrite() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let mut book = Book::open(&ctx, &user(h, Role::Member)).await.unwrap();
    let card = Card::parse(CARD).unwrap();
    let old = book.create("shop.vcf", &card).await.unwrap();
    assert_eq!(
        book.create("shop.vcf", &card)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    assert_eq!(
        book.create("other.vcf", &card)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        409
    );
    let other = CARD.replace("UID:shop", "UID:other");
    assert_eq!(
        book.replace("shop.vcf", old, &Card::parse(&other).unwrap())
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        409
    );
    let updated = CARD.replace("0100", "0101");
    let new = book
        .replace("shop.vcf", old, &Card::parse(&updated).unwrap())
        .await
        .unwrap();
    book.commit().await.unwrap();

    let mut second = Book::open(&ctx, &user(h, Role::Member)).await.unwrap();
    assert_eq!(
        second
            .replace("shop.vcf", old, &card)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    assert_eq!(
        second
            .delete("shop.vcf", old)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    assert_eq!(second.get("shop.vcf").await.unwrap(), Some((new, updated)));
    second.delete("shop.vcf", new).await.unwrap();
    assert_eq!(
        second
            .delete("shop.vcf", new)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    second.commit().await.unwrap();
}
