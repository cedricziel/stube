mod access;
mod birthdays;

use super::{Books, COLLECTIONS, Card, Contacts};
use std::sync::Arc;
use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    AccountId, Capability, HouseholdId, Language, Module, ModuleCtx, Principal, PrincipalKind,
    SharedMetrics, TxScope,
    authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite},
    ctx::{ModuleCtxBuilder, ModuleMetrics},
    principal::{Jti, Role, Scopes},
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer, NoSearch};

const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:shop\r\nFN:Café\r\nN:Shop;;;;\r\nitem1.TEL;TYPE=WORK:+15550100\r\nX-NOTE:unchanged\r\n text\r\nEND:VCARD\r\n";

async fn setup() -> (TestDb, ModuleCtx) {
    let db = TestDb::new().await.unwrap();
    migrate(
        db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module("contacts", Contacts::default().migrations()),
        ],
    )
    .await
    .unwrap();
    let ctx = context(&db);
    (db, ctx)
}

fn context(db: &TestDb) -> ModuleCtx {
    let schema = stube_authz::schema::compile(
        stube_authz::builtins::builtins()
            .iter()
            .map(|def| ("core", def))
            .chain([
                ("contacts", &COLLECTIONS.authz_type()),
                ("contacts", &super::ADDED.authz_type()),
            ]),
    )
    .unwrap();
    ModuleCtxBuilder::new(
        &Contacts::default().manifest(),
        ().into(),
        ModuleMetrics::new("contacts", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.db().clone(), "contacts").unwrap(),
    ))
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<()>(Capability::Jobs, Arc::new(()))
    .service::<()>(Capability::Events, Arc::new(()))
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
            "contacts",
        )),
    )
    .search(Arc::new(NoSearch))
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .unwrap()
}

fn user(household: HouseholdId, role: Role) -> Principal {
    let scopes = Scopes::from_iter(["contacts:read", "contacts:write"]);
    Principal::mint(PrincipalKind::User, Jti::new("phone"), scopes)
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
    let denied = Books::open(&ctx, &user(h, Role::Guest), true)
        .await
        .unwrap_err();
    assert_eq!(denied.status().as_u16(), 403);
}

#[tokio::test]
async fn household_card_isolation() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    for name in ["North", "South"] {
        let h = homes.create(name).await.unwrap().id;
        let mut book = Books::open(&ctx, &joined(&db, h).await, true)
            .await
            .unwrap();
        assert!(
            book.get(book.shared().unwrap(), "shop.vcf")
                .await
                .unwrap()
                .is_none()
        );
        let tag = book
            .create(
                book.shared().unwrap(),
                "shop.vcf",
                &Card::parse(CARD).unwrap(),
            )
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM cards")
            .fetch_one(book.tx.conn())
            .await
            .unwrap();
        assert_eq!(count, 1);
        let card = book
            .get(book.shared().unwrap(), "shop.vcf")
            .await
            .unwrap()
            .unwrap();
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
    let mut book = Books::open(&ctx, &joined(&db, h).await, true)
        .await
        .unwrap();
    let card = Card::parse(CARD).unwrap();
    let old = book
        .create(book.shared().unwrap(), "shop.vcf", &card)
        .await
        .unwrap();
    assert_eq!(
        book.create(book.shared().unwrap(), "shop.vcf", &card)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    assert_eq!(
        book.create(book.shared().unwrap(), "other.vcf", &card)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        409
    );
    let other = CARD.replace("UID:shop", "UID:other");
    assert_eq!(
        book.replace(
            book.shared().unwrap(),
            "shop.vcf",
            old,
            &Card::parse(&other).unwrap()
        )
        .await
        .unwrap_err()
        .status()
        .as_u16(),
        409
    );
    let updated = CARD.replace("0100", "0101");
    let new = book
        .replace(
            book.shared().unwrap(),
            "shop.vcf",
            old,
            &Card::parse(&updated).unwrap(),
        )
        .await
        .unwrap();
    book.commit().await.unwrap();

    let mut second = Books::open(&ctx, &joined(&db, h).await, true)
        .await
        .unwrap();
    assert_eq!(
        second
            .replace(second.shared().unwrap(), "shop.vcf", old, &card)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    assert_eq!(
        second
            .delete(second.shared().unwrap(), "shop.vcf", old)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    assert_eq!(
        second
            .get(second.shared().unwrap(), "shop.vcf")
            .await
            .unwrap(),
        Some((new, updated))
    );
    second
        .delete(second.shared().unwrap(), "shop.vcf", new)
        .await
        .unwrap();
    assert_eq!(
        second
            .delete(second.shared().unwrap(), "shop.vcf", new)
            .await
            .unwrap_err()
            .status()
            .as_u16(),
        412
    );
    second.commit().await.unwrap();
}

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    response::Response,
};
use http::{
    Request,
    header::{ETAG, IF_MATCH, IF_NONE_MATCH},
};
use tower::ServiceExt;

fn app(ctx: &ModuleCtx, principal: Principal) -> Router {
    let mut router = Router::new();
    for spec in crate::dav::routes() {
        router = router.route(spec.path, spec.handler);
    }
    router.layer(Extension(principal)).with_state(ctx.clone())
}

const SHOP: &str = "/dav/contacts/household/shop.vcf";

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    condition: Option<(http::HeaderName, &str)>,
    body: &str,
) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    if let Some((header, value)) = condition {
        request = request.header(header, value);
    }
    app.clone()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn conditional_card_transfer() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let phone = app(&ctx, joined(&db, h).await);
    let created = send(&phone, "PUT", SHOP, Some((IF_NONE_MATCH, "*")), CARD).await;
    assert_eq!(created.status(), 201);
    let duplicate = send(
        &phone,
        "PUT",
        "/dav/contacts/household/other.vcf",
        Some((IF_NONE_MATCH, "*")),
        CARD,
    )
    .await;
    assert_eq!(duplicate.status(), 403);
    let xml = to_bytes(duplicate.into_body(), 65536).await.unwrap();
    assert!(std::str::from_utf8(&xml).unwrap().contains(SHOP));
    let tag = created.headers()[ETAG].to_str().unwrap();
    let get = send(&phone, "GET", SHOP, None, "").await;
    assert_eq!(get.headers()[ETAG], tag);
    assert_eq!(to_bytes(get.into_body(), 65536).await.unwrap(), CARD);
    assert_eq!(
        send(&phone, "GET", SHOP, Some((IF_NONE_MATCH, tag)), "")
            .await
            .status(),
        304
    );
    assert_eq!(
        send(&phone, "DELETE", SHOP, Some((IF_MATCH, "*")), "")
            .await
            .status(),
        428
    );
    let edited = send(
        &phone,
        "PUT",
        SHOP,
        Some((IF_MATCH, tag)),
        &CARD.replace("0100", "0101"),
    )
    .await;
    assert_eq!(edited.status(), 204);
    assert_eq!(
        send(&phone, "DELETE", SHOP, Some((IF_MATCH, tag)), "")
            .await
            .status(),
        412
    );
    assert_eq!(
        send(
            &phone,
            "DELETE",
            SHOP,
            Some((IF_MATCH, edited.headers()[ETAG].to_str().unwrap())),
            ""
        )
        .await
        .status(),
        204
    );
    assert_eq!(send(&phone, "GET", SHOP, None, "").await.status(), 404);
    assert_eq!(
        send(&phone, "PUT", SHOP, Some((IF_NONE_MATCH, "*")), CARD)
            .await
            .status(),
        201
    );
    assert_eq!(send(&phone, "DELETE", SHOP, None, "").await.status(), 204);
    assert_eq!(send(&phone, "GET", SHOP, None, "").await.status(), 404);
}

#[tokio::test]
async fn denied_card_transfer() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let guest = app(&ctx, user(h, Role::Guest));
    for method in ["PUT", "DELETE", "HEAD", "GET"] {
        assert_eq!(send(&guest, method, SHOP, None, CARD).await.status(), 403);
    }
}

async fn discover(phone: &Router, path: &str) -> String {
    let request = Request::builder()
        .method("PROPFIND")
        .uri(path)
        .header("depth", "1")
        .body(Body::empty())
        .unwrap();
    let response = phone.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 207);
    String::from_utf8(
        to_bytes(response.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

#[tokio::test]
async fn discover_household_book() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let a = app(&ctx, joined(&db, h).await);
    let b = app(&ctx, joined(&db, h).await);
    assert_eq!(
        send(&a, "PUT", SHOP, Some((IF_NONE_MATCH, "*")), CARD)
            .await
            .status(),
        201
    );
    let home = discover(&b, "/dav/contacts/").await;
    assert!(home.contains("current-user-principal"));
    assert!(home.contains("/dav/contacts/household/"));
    assert!(home.contains("addressbook"));
    let principal = discover(&b, "/dav/contacts/me/").await;
    assert!(principal.contains("addressbook-home-set"));
    let listing = discover(&b, "/dav/contacts/household/").await;
    assert!(listing.contains(SHOP));
    assert!(listing.contains("getetag"));
    assert!(!listing.contains("15550100"));
}

#[tokio::test]
async fn guest_cannot_discover() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let guest = app(&ctx, user(h, Role::Guest));
    for method in ["PROPFIND", "OPTIONS"] {
        assert_eq!(
            send(&guest, method, "/dav/contacts/", None, "")
                .await
                .status(),
            403
        );
    }
}

#[tokio::test]
async fn capacity_preserves_export() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let mut book = Books::open(&ctx, &joined(&db, h).await, true)
        .await
        .unwrap();
    sqlx::query("INSERT INTO cards SELECT $1, i::text, i::text, gen_random_uuid(), $2 FROM generate_series(1,10000) AS i")
        .bind(h.uuid()).bind(CARD).execute(book.tx.conn()).await.unwrap();
    assert_eq!(
        book.create(
            book.shared().unwrap(),
            "shop.vcf",
            &Card::parse(CARD).unwrap()
        )
        .await
        .unwrap_err()
        .status()
        .as_u16(),
        507
    );
    assert_eq!(
        book.listing(book.shared().unwrap()).await.unwrap().len(),
        10_000
    );
}
const MULTIGET: &str = r#"<C:addressbook-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav">
<D:prop><D:getetag/><C:address-data/></D:prop>
<D:href>/dav/contacts/household/shop.vcf</D:href>
<D:href>/dav/contacts/household/missing.vcf</D:href>
</C:addressbook-multiget>"#;

#[tokio::test]
async fn second_member_multiget() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let a = app(&ctx, joined(&db, h).await);
    let b = app(&ctx, joined(&db, h).await);
    let created = send(&a, "PUT", SHOP, Some((IF_NONE_MATCH, "*")), CARD).await;
    let tag = created.headers()[ETAG].to_str().unwrap();
    let edited = CARD.replace("0100", "0101").replace("Café", "Café & Co.");
    assert_eq!(
        send(&a, "PUT", SHOP, Some((IF_MATCH, tag)), &edited)
            .await
            .status(),
        204
    );
    let response = send(&b, "REPORT", "/dav/contacts/household/", None, MULTIGET).await;
    assert_eq!(response.status(), 207);
    let xml = String::from_utf8(
        to_bytes(response.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(xml.contains("Café &amp; Co."));
    assert!(xml.contains("+15550101"));
    assert!(!xml.contains("+15550100"));
    assert!(xml.contains("404 Not Found"));
    let exported = send(&b, "GET", SHOP, None, "").await;
    assert_eq!(
        to_bytes(exported.into_body(), 65536)
            .await
            .unwrap()
            .as_ref(),
        edited.as_bytes()
    );
    for bad in [
        MULTIGET.replace("shop.vcf", "../private.vcf"),
        format!("<!DOCTYPE x>{MULTIGET}"),
        MULTIGET.repeat(2),
    ] {
        assert_eq!(
            send(&b, "REPORT", "/dav/contacts/household/", None, &bad)
                .await
                .status(),
            400
        );
    }
}

#[tokio::test]
async fn revoked_member_multiget() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let former = user(h, Role::Member).with_membership_role(Role::Guest);
    let response = send(
        &app(&ctx, former),
        "REPORT",
        "/dav/contacts/household/",
        None,
        MULTIGET,
    )
    .await;
    assert_eq!(response.status(), 403);
}

#[tokio::test]
async fn a_large_multiget_answers_what_fits_and_the_rest_on_asking_again() {
    let (db, ctx) = setup().await;
    let h = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let mut book = Books::open(&ctx, &joined(&db, h).await, true)
        .await
        .unwrap();
    sqlx::query("INSERT INTO cards SELECT $1, i::text, i::text, gen_random_uuid(), replace($2, 'UID:shop', 'UID:' || i) FROM generate_series(100,199) AS i")
        .bind(h.uuid()).bind(CARD.replace("unchanged", &"x".repeat(400_000)))
        .execute(book.tx.conn()).await.unwrap();
    book.commit().await.unwrap();
    let phone = app(&ctx, joined(&db, h).await);

    let mut wanted: Vec<String> = (100..200).map(|i| i.to_string()).collect();
    let mut answers = 0;
    let mut arrived = Vec::new();
    while !wanted.is_empty() {
        let hrefs: Vec<_> = wanted
            .iter()
            .map(|name| format!("<D:href>/dav/contacts/household/{name}</D:href>"))
            .collect();
        let hrefs = hrefs.concat();
        let query = format!(
            r#"<C:addressbook-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav"><D:prop><C:address-data/></D:prop>{hrefs}</C:addressbook-multiget>"#
        );
        let response = send(&phone, "REPORT", "/dav/contacts/household/", None, &query).await;
        assert_eq!(response.status(), 207);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert!(body.len() < 18 << 20, "{}", body.len());
        let body = String::from_utf8_lossy(&body);
        let before = wanted.len();
        for part in body.split("</D:response>") {
            if !part.contains("BEGIN:VCARD") {
                continue;
            }
            let name = part
                .split("/dav/contacts/household/")
                .nth(1)
                .and_then(|rest| rest.split('<').next())
                .unwrap();
            assert!(part.contains("200 OK"), "{name}");
            assert!(part.contains(&format!("UID:{name}")), "{name}");
            assert!(part.contains(&"x".repeat(400_000)), "{name}");
            arrived.push(name.to_owned());
        }
        wanted = body
            .split("</D:response>")
            .filter(|part| part.contains("507 Insufficient Storage"))
            .filter_map(|part| part.split("/dav/contacts/household/").nth(1))
            .filter_map(|rest| rest.split('<').next())
            .map(str::to_owned)
            .collect();
        assert!(wanted.len() < before, "asking again brought nothing");
        answers += 1;
    }
    assert_eq!(answers, 3);
    arrived.sort();
    let all: Vec<_> = (100..200).map(|i| i.to_string()).collect();
    assert_eq!(arrived, all, "every card exactly once");
}

#[derive(Default)]
struct Archive(std::collections::BTreeMap<String, Vec<u8>>);

impl stube_sdk::exports::ExportSink for Archive {
    fn file<'a>(
        &'a mut self,
        path: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::exports::FileWriter<'a>, stube_sdk::Problem>>
    {
        let file = self.0.entry(path.to_owned()).or_default();
        Box::pin(async move { Ok(stube_sdk::exports::FileWriter::new(file)) })
    }
}

/// An account that belongs to the household in the database, which exports look up.
async fn joined(db: &TestDb, home: HouseholdId) -> Principal {
    let person = user(home, Role::Member);
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id,kind,username,display_name,created_at)
         VALUES ($1,'person',$1::text,'Person',now())",
    )
    .bind(person.account_id().unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,'member',now())",
    )
    .bind(home)
    .bind(person.account_id().unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    person
}

async fn exported(
    ctx: &ModuleCtx,
    home: HouseholdId,
    target: stube_sdk::exports::ExportTarget,
) -> Vec<(String, String)> {
    use stube_sdk::exports::Exporter as _;
    let scope = TxScope::for_job(home, "core.export");
    let mut archive = Archive::default();
    Contacts::default()
        .export(ctx, &scope, target, &mut archive)
        .await
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    archive.0.into_iter().map(|(k, v)| (k, text(v))).collect()
}

fn card(uid: &str) -> String {
    CARD.replace("UID:shop", &format!("UID:{uid}"))
}

/// A household where Anna has a private contact and two shared ones, and Bert a private one.
async fn exporting() -> (TestDb, ModuleCtx, HouseholdId, [Principal; 2]) {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let home = homes.create("Home").await.unwrap().id;
    let away = homes.create("Away").await.unwrap().id;
    let people = [
        joined(&db, home).await,
        joined(&db, home).await,
        joined(&db, away).await,
    ];
    for (person, private, uid) in [
        (0, true, "anna"),
        (0, false, "b"),
        (0, false, "a"),
        (1, true, "bert"),
        (2, true, "away"),
        (2, false, "other"),
    ] {
        let mut books = Books::open(&ctx, &people[person], true).await.unwrap();
        let place = if private {
            books.private.unwrap()
        } else {
            books.shared().unwrap()
        };
        // A card without a final newline must still end where the next one begins.
        let source = card(uid);
        let card = Card::parse(source.trim_end()).unwrap();
        let href = format!("{uid}.vcf");
        books.create(place, &href, &card).await.unwrap();
        books.commit().await.unwrap();
    }
    let [anna, bert, _] = people;
    (db, ctx, home, [anna, bert])
}

#[tokio::test]
async fn household_export_leaves_private_out_with_a_fixed_note() {
    use stube_sdk::exports::ExportTarget::Household;
    let (db, ctx, home, _) = exporting().await;
    let files = exported(&ctx, home, Household).await;
    let shared = card("a") + &card("b");
    assert_eq!(files[0], ("contacts/household.vcf".to_owned(), shared));
    assert_eq!(files[1].0, "contacts/private.txt");
    // The same words where nobody has a private contact.
    let empty = Households::new(db.db().clone())
        .create("Empty")
        .await
        .unwrap();
    let note = exported(&ctx, empty.id, Household).await;
    assert_eq!(note[1..], files[1..]);
}

#[tokio::test]
async fn account_export_holds_only_my_private_book() {
    use stube_sdk::exports::ExportTarget::Account;
    let (db, ctx, home, [anna, bert]) = exporting().await;
    for (person, uid) in [(&anna, "anna"), (&bert, "bert")] {
        let files = exported(&ctx, home, Account(person.account_id().unwrap())).await;
        assert_eq!(files, [("contacts/private.vcf".to_owned(), card(uid))]);
    }
    // An export that was asked for before its owner left.
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE account_id=$1")
        .bind(anna.account_id().unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let left = exported(&ctx, home, Account(anna.account_id().unwrap())).await;
    assert_eq!(left, []);
}

#[tokio::test]
async fn private_book_is_deleted_after_30_days() {
    let (db, ctx, home, [anna, _]) = exporting().await;
    let account = anna.account_id().unwrap();
    let scope = TxScope::for_job(home, "contacts.members");
    let membership = async |statement: &'static str| {
        let mut tx = db.db().instance_tx().await.unwrap();
        let query = sqlx::query(statement).bind(home).bind(account);
        query.execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    };
    let ago = async |days: i32| {
        let mut tx = ctx.begin(&scope).await.unwrap();
        let query =
            "UPDATE books SET left_at=now()-make_interval(days=>$1) WHERE left_at IS NOT NULL";
        let done = sqlx::query(query).bind(days).execute(tx.conn()).await;
        tx.commit().await.unwrap();
        done.unwrap().rows_affected()
    };
    let old = Books::open(&ctx, &anna, false)
        .await
        .unwrap()
        .private
        .unwrap();
    membership("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2").await;
    // No event arrived: the job sees for itself who left, and the days begin then.
    COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(ago(29).await, 1);
    COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(ago(31).await, 1);
    COLLECTIONS.tidy(&ctx, &scope).await.unwrap();
    assert_eq!(ago(31).await, 0);

    membership("INSERT INTO core.memberships (household_id,account_id,role,created_at) VALUES ($1,$2,'member',now())").await;
    let mut books = Books::open(&ctx, &anna, false).await.unwrap();
    let new = books.private.unwrap();
    assert_ne!(new.id(), old.id());
    assert!(books.get(new, "anna.vcf").await.unwrap().is_none());
    let shared = books.shared().unwrap();
    assert!(books.get(shared, "a.vcf").await.unwrap().is_some());
    // Bert's private contact and the two shared ones.
    let cards: i64 = sqlx::query_scalar("SELECT count(*) FROM cards")
        .fetch_one(books.tx.conn())
        .await
        .unwrap();
    assert_eq!(cards, 3);
    let grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_tuples WHERE object_type='contacts/book' AND subject_id=$1",
    )
    .bind(account)
    .fetch_one(books.tx.conn())
    .await
    .unwrap();
    assert_eq!(grants, 1);
}

async fn put(db: &TestDb, ctx: &ModuleCtx, h: HouseholdId, href: &str, source: &str) {
    let mut book = Books::open(ctx, &joined(db, h).await, true).await.unwrap();
    book.create(book.shared().unwrap(), href, &Card::parse(source).unwrap())
        .await
        .unwrap();
    book.commit().await.unwrap();
}

async fn sql(db: &TestDb, ctx: &ModuleCtx, h: HouseholdId, statement: &'static str) {
    let mut book = Books::open(ctx, &joined(db, h).await, true).await.unwrap();
    sqlx::query(statement)
        .execute(book.tx.conn())
        .await
        .unwrap();
    book.commit().await.unwrap();
}

async fn names(ctx: &ModuleCtx, h: HouseholdId, q: &str) -> Vec<String> {
    let found =
        super::summaries::find(ctx, &user(h, Role::Member), None, q, Language::English).await;
    let found = found.unwrap();
    found.into_iter().map(|row| row.summary.name).collect()
}

#[tokio::test]
async fn lists_older_cards_before_they_have_a_summary() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    for n in 0..40 {
        let source = CARD.replace("shop", &format!("shop-{n}"));
        put(&db, &ctx, h, &format!("{n}.vcf"), &source).await;
    }
    sql(
        &db,
        &ctx,
        h,
        "UPDATE cards SET summary=NULL WHERE href<>'7.vcf'",
    )
    .await;
    assert_eq!(names(&ctx, h, "").await.len(), 40);
    // Two people can open the list at once, and the revisions stay.
    sql(&db, &ctx, h, "UPDATE cards SET summary=NULL").await;
    let (one, two) = tokio::join!(names(&ctx, h, "cafe"), names(&ctx, h, "5550100"));
    assert_eq!((one.len(), two.len()), (40, 40));
}

#[tokio::test]
async fn a_slow_book_shows_what_is_read_so_far() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    for n in 0..20 {
        let source = CARD.replace("shop", &format!("shop-{n}"));
        put(&db, &ctx, h, &format!("{n}.vcf"), &source).await;
    }
    sql(&db, &ctx, h, "UPDATE cards SET summary=NULL").await;
    let member = joined(&db, h).await;
    for shown in [15, 20] {
        let none = std::time::Duration::ZERO;
        let found =
            super::summaries::find_within(&ctx, &member, None, "", Language::English, none).await;
        assert_eq!(found.unwrap().len(), shown);
    }
}

#[tokio::test]
async fn an_unreadable_card_never_stops_the_list() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    // The version before took this line.
    let odd = CARD
        .replace("X-NOTE", "\"x:y\".NOTE")
        .replace("shop", "odd");
    put(&db, &ctx, h, "odd.vcf", &odd).await;
    put(&db, &ctx, h, "shop.vcf", CARD).await;
    sql(&db, &ctx, h, "UPDATE cards SET summary=NULL").await;
    sql(
        &db,
        &ctx,
        h,
        "UPDATE cards SET payload='no card' WHERE href='shop.vcf'",
    )
    .await;
    assert_eq!(names(&ctx, h, "").await, ["Café", "Unreadable contact"]);
}

#[tokio::test]
async fn only_the_stand_in_for_an_unreadable_card_is_translated() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    // Somebody really has this name.
    let named = CARD.replace("Café", "Unreadable contact");
    put(&db, &ctx, h, "named.vcf", &named).await;
    put(&db, &ctx, h, "shop.vcf", &CARD.replace("shop", "odd")).await;
    // As the version before stored both: without a word on which one is the stand-in.
    sql(
        &db,
        &ctx,
        h,
        "UPDATE cards SET payload='no card',
                summary=summary||'{\"name\":\"Unreadable contact\",\"phones\":[]}'
         WHERE href='shop.vcf'",
    )
    .await;
    sql(
        &db,
        &ctx,
        h,
        "UPDATE cards SET summary=summary-'unreadable'",
    )
    .await;

    let member = user(h, Role::Member);
    for (language, stand_in) in [
        (Language::German, "Nicht lesbarer Kontakt"),
        (Language::GermanFormal, "Nicht lesbarer Kontakt"),
        (Language::English, "Unreadable contact"),
    ] {
        let found = async |q: &str| {
            let rows = super::summaries::find(&ctx, &member, None, q, language).await;
            let named = rows.unwrap().into_iter();
            named
                .map(|row| (row.href, row.summary.name))
                .collect::<Vec<_>>()
        };
        let mut all = found("").await;
        all.sort();
        let stand_in = ("shop.vcf".to_owned(), stand_in.to_owned());
        let person = ("named.vcf".to_owned(), "Unreadable contact".to_owned());
        assert_eq!(all, [person, stand_in.clone()], "{language:?}");
        // It is found by the words that are shown.
        assert!(found(&stand_in.1).await.contains(&stand_in), "{language:?}");
    }
}

#[tokio::test]
async fn list_does_not_read_photos() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    put(&db, &ctx, h, "shop.vcf", CARD).await;
    // Reading this card would fail.
    sql(&db, &ctx, h, "UPDATE cards SET payload='not a card'").await;
    assert_eq!(names(&ctx, h, "").await, ["Café"]);
}

#[tokio::test]
async fn searches_ten_thousand_contacts() {
    let (db, ctx) = setup().await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    put(&db, &ctx, h, "shop.vcf", CARD).await;
    sql(
        &db,
        &ctx,
        h,
        "INSERT INTO cards SELECT household_id,n||'.vcf',n::text,etag,payload,
                jsonb_set(summary,'{name}',to_jsonb('Contact '||n))
         FROM cards, generate_series(1,9999) AS n WHERE href='shop.vcf'",
    )
    .await;
    let started = std::time::Instant::now();
    assert_eq!(names(&ctx, h, "contact 999").await.len(), 19);
    assert!(started.elapsed().as_secs() < 10);
}

/// The database of the version before, with a household and a member of it.
async fn before(migrations: usize) -> (TestDb, ModuleCtx, HouseholdId, Principal) {
    let db = TestDb::new().await.unwrap();
    let ctx = upgraded(&db, migrations).await;
    let homes = Households::new(db.db().clone());
    let h = homes.create("Home").await.unwrap().id;
    let member = joined(&db, h).await;
    (db, ctx, h, member)
}

/// Runs the first migrations of Contacts.
async fn upgraded(db: &TestDb, migrations: usize) -> ModuleCtx {
    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        MigrationSource::module("contacts", &Contacts::default().migrations()[..migrations]),
    ];
    migrate(db.db(), &sources).await.unwrap();
    context(db)
}

#[tokio::test]
async fn existing_cards_stay_shared_with_their_etags() {
    let (db, ctx, h, member) = before(3).await;
    let scope = TxScope::from_principal(&member).unwrap();
    let etag = uuid::Uuid::now_v7();
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("INSERT INTO cards VALUES ($1,'shop.vcf','shop',$2,$3)")
        .bind(h.uuid())
        .bind(etag)
        .bind(CARD)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    upgraded(&db, Contacts::default().migrations().len()).await;
    let mut books = Books::open(&ctx, &member, true).await.unwrap();
    let shared = books.shared().unwrap();
    let found = books.get(shared, "shop.vcf").await.unwrap();
    assert_eq!(found, Some((etag, CARD.to_owned())));
    let listed = books.listing(shared).await.unwrap();
    assert_eq!(listed, [("shop.vcf".to_owned(), etag)]);
}

#[tokio::test]
async fn existing_contacts_keep_book_and_etag() {
    let (db, ctx, h, member) = before(5).await;
    let scope = TxScope::from_principal(&member).unwrap();
    let (shared, own) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    let account = member.account_id().unwrap();
    let mut tx = ctx.begin(&scope).await.unwrap();
    for (id, owner) in [(shared, None), (own, Some(account))] {
        sqlx::query("INSERT INTO books (household_id,id,account_id) VALUES ($1,$2,$3)")
            .bind(h.uuid())
            .bind(id)
            .bind(owner)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    let everyone = SubjectRef::new("core/household", h.uuid()).with_relation("edit");
    let grants = [
        (shared, "member", everyone),
        (
            own,
            "owner",
            SubjectRef::new("core/account", account.uuid()),
        ),
    ]
    .map(|(book, relation, who)| {
        let book = ObjectRef::new("contacts/book", book);
        TupleWrite::permanent(TupleKey::new(book, relation, who))
    });
    let authz = ctx.authz().unwrap();
    authz.write(&mut tx, &member, &grants, &[]).await.unwrap();
    let tags = [uuid::Uuid::now_v7(), uuid::Uuid::now_v7()];
    for (book, etag) in [(None, tags[0]), (Some(own), tags[1])] {
        // One name in both books.
        sqlx::query(
            "INSERT INTO cards (household_id,href,uid,etag,payload,book_id)
             VALUES ($1,'shop.vcf','shop',$2,$3,$4)",
        )
        .bind(h.uuid())
        .bind(etag)
        .bind(CARD)
        .bind(book)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    upgraded(&db, Contacts::default().migrations().len()).await;
    let mut books = Books::open(&ctx, &member, true).await.unwrap();
    let places = [books.shared().unwrap(), books.private.unwrap()];
    assert_eq!(places.map(super::Place::id), [shared, own]);
    for (place, etag) in places.into_iter().zip(tags) {
        let found = books.get(place, "shop.vcf").await.unwrap();
        assert_eq!(found, Some((etag, CARD.to_owned())));
    }
}

/// A book of this person with the contact of its name in it.
async fn added(ctx: &ModuleCtx, who: &Principal, name: &str) -> super::Place {
    let mut books = Books::open(ctx, who, true).await.unwrap();
    let made = super::ADDED
        .create(ctx, &mut books.tx, who, name, &[])
        .await;
    let id = made.unwrap().id;
    books.commit().await.unwrap();
    let mut books = Books::open(ctx, who, true).await.unwrap();
    let place = books.numbered(&id.to_string()).unwrap();
    let source = card(name);
    let card = Card::parse(&source).unwrap();
    books.create(place, "club.vcf", &card).await.unwrap();
    books.commit().await.unwrap();
    place
}

#[tokio::test]
async fn default_books_ignore_added_ones() {
    let (_db, ctx, home, [anna, bert]) = exporting().await;
    let scope = TxScope::for_job(home, "contacts.members");
    let books = Books::open(&ctx, &anna, false).await.unwrap();
    let default = [books.shared, books.private];
    drop(books);

    let club = added(&ctx, &anna, "Club").await;
    // Its owner deleted their account while others could see it.
    let orphan = added(&ctx, &anna, "Choir").await;
    let mut tx = ctx.begin(&scope).await.unwrap();
    sqlx::query("UPDATE books SET account_id=NULL WHERE id=$1")
        .bind(orphan.id())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    COLLECTIONS.tidy(&ctx, &scope).await.unwrap();

    let books = Books::open(&ctx, &anna, false).await.unwrap();
    assert_eq!([books.shared, books.private], default);
    assert!(books.places().any(|place| place == club));
    assert_eq!(books.name(club), "Club");
    drop(books);
    // Nobody else finds it, or a contact in it.
    let books = Books::open(&ctx, &bert, false).await.unwrap();
    assert_eq!(books.places().count(), 2);
    assert!(books.named(&club.global()).is_err());
    drop(books);
    let all = super::summaries::find(&ctx, &bert, Some("all"), "", Language::English).await;
    let books: Vec<_> = all.unwrap().into_iter().map(|row| row.place).collect();
    assert_eq!(books.len(), 3);
    assert!(!books.contains(&club) && !books.contains(&orphan));
}

/// The files of an added book in an export.
fn files_of(place: super::Place, name: &str) -> [(String, String); 2] {
    let folder = format!("contacts/added/{}", place.id());
    [
        (
            format!("{folder}/book.json"),
            format!(r#"{{"name":"{name}"}}"#),
        ),
        (format!("{folder}/contacts.vcf"), card(name)),
    ]
}

#[tokio::test]
async fn account_export_holds_my_added_books() {
    use stube_sdk::exports::ExportTarget::Account;
    let (_db, ctx, home, [anna, bert]) = exporting().await;
    let files = async |who: &Principal| {
        let files = exported(&ctx, home, Account(who.account_id().unwrap())).await;
        let (added, rest) = files
            .into_iter()
            .partition::<Vec<_>, _>(|(path, _)| path.starts_with("contacts/added/"));
        assert_eq!(rest.len(), 1);
        added
    };
    let club = added(&ctx, &anna, "Club").await;
    let gone = added(&ctx, &anna, "Gone").await;
    let orphan = added(&ctx, &anna, "Choir").await;
    let theirs = added(&ctx, &bert, "Team").await;
    let mut tx = ctx.begin(&TxScope::for_job(home, "test")).await.unwrap();
    for (statement, id) in [
        ("UPDATE books SET deleted_at=now() WHERE id=$1", gone.id()),
        ("UPDATE books SET account_id=NULL WHERE id=$1", orphan.id()),
    ] {
        let done = sqlx::query(statement).bind(id).execute(tx.conn()).await;
        done.unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(files(&anna).await, files_of(club, "Club"));
    assert_eq!(files(&bert).await, files_of(theirs, "Team"));
}

#[tokio::test]
async fn household_export_holds_only_what_everyone_sees() {
    use stube_sdk::{
        authz::{SubjectRef, TupleKey, TupleWrite},
        exports::ExportTarget::Household,
    };
    let (_db, ctx, home, [anna, bert]) = exporting().await;
    let before = exported(&ctx, home, Household).await;
    let club = added(&ctx, &anna, "Club").await;
    let share = async |subject| {
        let mut tx = ctx.begin(&TxScope::for_job(home, "test")).await.unwrap();
        let key = TupleKey::new(super::ADDED.object(club.id()), "viewer", subject);
        let grant = [TupleWrite::permanent(key)];
        let authz = ctx.authz().unwrap();
        authz.write(&mut tx, &anna, &grant, &[]).await.unwrap();
        tx.commit().await.unwrap();
    };
    // The note is the same, and one person who sees it is not everyone.
    let one = bert.account_id().unwrap().uuid();
    share(SubjectRef::new("core/account", one)).await;
    assert_eq!(exported(&ctx, home, Household).await, before);
    share(SubjectRef::new("core/household", home.uuid()).with_relation("edit")).await;
    let mut files = exported(&ctx, home, Household).await;
    let added: Vec<_> = files
        .extract_if(.., |(path, _)| path.starts_with("contacts/added/"))
        .collect();
    assert_eq!(added, files_of(club, "Club"));
    assert_eq!(files, before);
}

#[tokio::test]
async fn guest_export_leaves_out_what_is_shared() {
    use stube_sdk::{
        authz::{SubjectRef, TupleKey, TupleWrite},
        exports::ExportTarget::Account,
    };
    let (db, ctx, home, [anna, bert]) = exporting().await;
    let (shared, alone) = (
        added(&ctx, &anna, "Club").await,
        added(&ctx, &anna, "Choir").await,
    );
    let mut tx = ctx.begin(&TxScope::for_job(home, "test")).await.unwrap();
    let person = SubjectRef::new("core/account", bert.account_id().unwrap().uuid());
    let key = TupleKey::new(super::ADDED.object(shared.id()), "editor", person);
    let grant = [TupleWrite::permanent(key)];
    let authz = ctx.authz().unwrap();
    authz.write(&mut tx, &anna, &grant, &[]).await.unwrap();
    tx.commit().await.unwrap();
    let role = async |role: &str| {
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
            .bind(role)
            .bind(anna.account_id().unwrap())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let files = async || {
        let files = exported(&ctx, home, Account(anna.account_id().unwrap())).await;
        let files = files.into_iter();
        files
            .filter(|(path, _)| path.starts_with("contacts/added/"))
            .collect::<Vec<_>>()
    };
    let both = [files_of(shared, "Club"), files_of(alone, "Choir")].concat();
    assert_eq!(files().await, both);
    role("guest").await;
    // Not even its name, and nothing says that something is missing.
    assert_eq!(files().await, files_of(alone, "Choir"));
    role("member").await;
    assert_eq!(files().await, both);
}
