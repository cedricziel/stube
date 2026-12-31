//! A change that waits is checked against the access that applies when it is saved.
use super::*;
use http::header::CONTENT_TYPE;
use std::time::Duration;
use stube_sdk::{
    AllContributions, ContributionError, ContributionValidator, Module as _, ModulesConfig,
    Registry, RouteSpec, Validators,
    authz::{AuthzTypeDef, SubjectRef, TupleKey, TupleWrite},
    contributions::collect,
    mcp::{ToolCallCtx, ToolReplay, ToolSpec},
    web::WebBundle,
};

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

/// Waits until this many statements of the database wait for a lock.
async fn waiting(db: &TestDb, many: i64) {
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

async fn in_time<T>(work: impl Future<Output = T>) -> T {
    let done = tokio::time::timeout(Duration::from_secs(20), work).await;
    done.expect("requests wait for each other")
}

fn share(place: crate::Place, role: &str, who: &Principal) -> TupleKey {
    let who = SubjectRef::new("core/account", who.account_id().unwrap().uuid());
    TupleKey::new(crate::ADDED.object(place.id()), role, who)
}

/// Ends the first shares and adds the second ones, up to the commit.
async fn shares(
    ctx: &ModuleCtx,
    home: HouseholdId,
    (add, end): (&[TupleKey], &[TupleKey]),
) -> stube_sdk::HouseholdTx {
    let scope = TxScope::for_job(home, "contacts.added");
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

struct Accept;
impl ContributionValidator for Accept {
    fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

/// The route that adds a contact, as the module offers it.
fn adding(who: &Principal, ctx: &ModuleCtx) -> Router {
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    validators.register::<ToolSpec>(Box::new(Accept)).unwrap();
    validators.register::<WebBundle>(Box::new(Accept)).unwrap();
    let types = validators.register::<AuthzTypeDef>(Box::new(Accept));
    types.unwrap();
    let mut registry = Registry::default();
    for &capability in Capability::KNOWN {
        registry.provide(capability);
    }
    registry.register(Box::new(Contacts::default())).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let offered = collect(&order, &validators).unwrap().contributions;
    let mut all = offered.get::<RouteSpec>().map(|(_, route)| route);
    let add = all.find(|route| route.path == "/cards" && route.method == "POST");
    let router = Router::new().route("/cards", add.unwrap().handler.clone());
    router.layer(Extension(who.clone())).with_state(ctx.clone())
}

/// Saves a new contact in this way, and gets this status.
async fn save(ctx: &ModuleCtx, who: &Principal, place: crate::Place, way: Way) -> u16 {
    let input = serde_json::json!({"book": place.global(), "name": "Shop"});
    let answer = match way {
        Way::Assistant => {
            let module = Contacts::default();
            module.start(ctx.clone()).await.unwrap();
            let answer = module.call_tool(&call(who), "create_card", input).await;
            return answer.map_or_else(|error| error.status().as_u16(), |_| 201);
        }
        Way::Rest => {
            let json = Some((CONTENT_TYPE, "application/json"));
            send(
                &adding(who, ctx),
                "POST",
                "/cards",
                json,
                &input.to_string(),
            )
            .await
        }
        Way::Phone => {
            let path = format!("/dav/contacts/{}/new.vcf", place.id());
            let none = Some((IF_NONE_MATCH, "*"));
            send(&app(ctx, who.clone()), "PUT", &path, none, CARD).await
        }
    };
    answer.status().as_u16()
}

#[tokio::test]
async fn waiting_request_gets_the_access_of_now() {
    const LEAVE: &str = "DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2";
    const GUEST: &str =
        "UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2";
    for (change, status) in [("ended", 404), ("lowered", 403), (GUEST, 403), (LEAVE, 401)] {
        for way in WAYS {
            let (db, ctx, home, [anna, bert]) = exporting().await;
            let club = added(&ctx, &anna, "Club").await;
            let [edits, views] = ["editor", "viewer"].map(|role| [share(club, role, &bert)]);
            let before = shares(&ctx, home, (&edits, &[])).await;
            before.commit().await.unwrap();
            let mut members = db.db().instance_tx().await.unwrap();
            let sharing = match change {
                "ended" => Some(shares(&ctx, home, (&[], &edits)).await),
                "lowered" => Some(shares(&ctx, home, (&views, &edits)).await),
                statement => {
                    let account = bert.account_id().unwrap();
                    let done = sqlx::query(statement).bind(home).bind(account);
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
        }
    }
}

/// The request waits for the book while the owner ends the share. Whichever is first, nothing
/// is saved after the share has ended.
#[tokio::test]
async fn nothing_is_saved_after_a_share_ended() {
    for way in WAYS {
        let (db, ctx, home, [anna, bert]) = exporting().await;
        let club = added(&ctx, &anna, "Club").await;
        let edits = [share(club, "editor", &bert)];
        let before = shares(&ctx, home, (&edits, &[])).await;
        before.commit().await.unwrap();
        let mut busy = Books::open(&ctx, &anna, true).await.unwrap();
        busy.lock(club).await.unwrap();
        let contacts = async || {
            let mut books = Books::open(&ctx, &anna, false).await.unwrap();
            books.listing(club).await.unwrap().len()
        };
        let owner = async {
            waiting(&db, 1).await;
            let ended = async {
                let sharing = shares(&ctx, home, (&[], &edits)).await;
                sharing.commit().await.unwrap();
                contacts().await
            };
            let (ended, ()) = tokio::join!(ended, async {
                // Until the share has ended, or waits for what is being saved.
                let limit = Duration::from_secs(2);
                let _ = tokio::time::timeout(limit, waiting(&db, 2)).await;
                drop(busy);
            });
            ended
        };
        let (_, then) = in_time(Box::pin(async {
            tokio::join!(save(&ctx, &bert, club, way), owner)
        }))
        .await;
        assert_eq!(contacts().await, then, "{way:?}");
    }
}

/// Each of these changes access itself, so it holds access alone from the start.
#[tokio::test]
async fn two_that_change_access_at_once_both_succeed() {
    let (_db, ctx, _, [anna, bert]) = exporting().await;
    let module = Contacts::default();
    module.start(ctx.clone()).await.unwrap();
    let (anna, bert) = (call(&anna), call(&bert));
    for round in 0..5 {
        let name = serde_json::json!({"name": format!("New {round}")});
        let create = |who| module.call_tool(who, "create_book", name.clone());
        let done = in_time(Box::pin(async {
            tokio::join!(create(&anna), create(&anna), create(&bert))
        }))
        .await;
        for done in [done.0, done.1, done.2] {
            done.unwrap();
        }
    }
}
