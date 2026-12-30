//! A change that waits is checked against the access that applies when it is saved.
use super::*;
use std::time::Duration;

/// How many statements of this database wait for a lock.
async fn waiters(db: &TestDb) -> i64 {
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query_scalar(
        "SELECT count(DISTINCT l.pid) FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid
         WHERE NOT l.granted AND a.datname=current_database()",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap()
}

async fn in_time<T>(work: impl Future<Output = T>) -> T {
    let done = tokio::time::timeout(Duration::from_secs(20), work).await;
    done.expect("requests wait for each other")
}

fn editor(club: Uuid, person: &Principal) -> TupleKey {
    let person = SubjectRef::new("core/account", person.account_id().unwrap().uuid());
    TupleKey::new(crate::ADDED.object(club), "editor", person)
}

/// What the owner or the household changes while a request of Bert waits.
#[derive(Debug, Clone, Copy)]
enum Change {
    Ended,
    Lowered,
    Guest,
    Left,
}

/// How a request comes in.
#[derive(Debug, Clone, Copy)]
enum Way {
    Rest,
    Assistant,
    Phone,
}

/// Bert saves a new event in the calendar, and gets this status.
async fn save(ctx: &ModuleCtx, bert: &Principal, club: Uuid, way: Way) -> u16 {
    let (id, calendar) = (Uuid::now_v7(), format!("stube:calendar:added:{club}"));
    match way {
        Way::Rest => {
            let input = json!({"calendar": calendar, "ical": PICKUP});
            let answer = rest(ctx, bert.clone(), id, Some(input)).await;
            answer.status().as_u16()
        }
        Way::Assistant => {
            let module = Calendar::default();
            module.start(ctx.clone()).await.unwrap();
            let id = format!("stube:calendar:event:{id}");
            let input = json!({"calendar": calendar, "id": id, "ical": PICKUP});
            let bert = call(bert.clone());
            let answer = module.call_tool(&bert, "put_event", input);
            answer.await.map_or_else(|e| e.status().as_u16(), |_| 201)
        }
        Way::Phone => {
            let mut router = Router::new();
            for spec in crate::dav::routes() {
                router = router.route(spec.path, spec.handler);
            }
            let request = Request::put(format!("/dav/calendar/{club}/{id}.ics"))
                .header("content-type", "text/calendar")
                .header("if-none-match", "*")
                .body(Body::from(PICKUP))
                .unwrap();
            let router = router.layer(Extension(bert.clone()));
            let answer = router.with_state(ctx.clone()).oneshot(request).await;
            answer.unwrap().status().as_u16()
        }
    }
}

#[tokio::test]
async fn waiting_request_gets_the_access_of_now() {
    for (change, status) in [
        (Change::Ended, 404),
        (Change::Lowered, 403),
        (Change::Guest, 403),
        (Change::Left, 401),
    ] {
        for way in [Way::Rest, Way::Assistant, Way::Phone] {
            let (db, ctx, [anna, bert], _) = exporting().await;
            let scope = TxScope::for_job(anna.household_id().unwrap(), "calendar.added");
            let club = club(&ctx, &anna).await;
            let_in(&ctx, &scope, club, "editor", &bert).await;
            let mut sharing = ctx.begin(&scope).await.unwrap();
            let mut members = db.db().instance_tx().await.unwrap();
            let key = editor(club, &bert);
            let viewer = TupleKey::new(key.object.clone(), "viewer", key.subject.clone());
            let views = match change {
                Change::Lowered => vec![TupleWrite::permanent(viewer)],
                _ => Vec::new(),
            };
            let gone = [key];
            match change {
                Change::Ended | Change::Lowered => {
                    let authz = ctx.authz().unwrap();
                    let done = authz.write_scoped(&mut sharing, &scope, &views, &gone);
                    done.await.unwrap();
                }
                Change::Guest | Change::Left => {
                    let statement = match change {
                        Change::Guest => GUEST,
                        _ => LEAVE,
                    };
                    let done = sqlx::query(statement)
                        .bind(bert.household_id().unwrap())
                        .bind(bert.account_id().unwrap());
                    done.execute(members.conn()).await.unwrap();
                }
            }
            let (answer, ()) = in_time(Box::pin(async {
                tokio::join!(save(&ctx, &bert, club, way), async {
                    someone_waits(&db).await;
                    sharing.commit().await.unwrap();
                    members.commit().await.unwrap();
                })
            }))
            .await;
            assert_eq!(answer, status, "{change:?} {way:?}");
        }
    }
}

/// The request waits for the calendar while the owner ends the share. Whichever is first,
/// nothing is saved after the share has ended.
#[tokio::test]
async fn nothing_is_saved_after_a_share_ended() {
    let (db, ctx, [anna, bert], _) = exporting().await;
    let home = anna.household_id().unwrap();
    let scope = TxScope::for_job(home, "calendar.added");
    let club = club(&ctx, &anna).await;
    let_in(&ctx, &scope, club, "editor", &bert).await;
    let mut busy = Store::open(&ctx, &anna, true).await.unwrap();
    let place = busy.numbered(club).unwrap();
    busy.lock(place).await.unwrap();

    let ended = async {
        let mut sharing = ctx.begin(&scope).await.unwrap();
        let authz = ctx.authz().unwrap();
        let key = [editor(club, &bert)];
        let done = authz.write_scoped(&mut sharing, &scope, &[], &key).await;
        done.unwrap();
        sharing.commit().await.unwrap();
        all(&ctx, home, CLUB_EVENTS).await.len()
    };
    let owner = async {
        someone_waits(&db).await;
        let (ended, ()) = tokio::join!(ended, async {
            // Until the share has ended, or waits for what is being saved.
            for _ in 0..200 {
                if waiters(&db).await > 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            drop(busy);
        });
        ended
    };
    let (_, then) = in_time(Box::pin(async {
        tokio::join!(save(&ctx, &bert, club, Way::Rest), owner)
    }))
    .await;
    assert_eq!(all(&ctx, home, CLUB_EVENTS).await.len(), then);
}

/// Two people save at the same time, while neither has finished.
#[tokio::test]
async fn people_who_save_do_not_wait_for_each_other() {
    let (_db, ctx, [anna, bert], _) = exporting().await;
    let first = Store::open(&ctx, &anna, true).await.unwrap();
    let second = in_time(Store::open(&ctx, &bert, true)).await.unwrap();
    first.commit().await.unwrap();
    second.commit().await.unwrap();
}

/// Hiding or colouring a calendar changes only what one person sees.
#[tokio::test]
async fn own_display_does_not_wait_for_people_who_save() {
    let (_db, ctx, [anna, bert], _) = exporting().await;
    let club = club(&ctx, &bert).await;
    let module = Calendar::default();
    module.start(ctx.clone()).await.unwrap();
    let saving = Store::open(&ctx, &anna, true).await.unwrap();
    let input = json!({"calendar": format!("stube:calendar:added:{club}"), "hidden": true});
    let bert = call(bert);
    let hidden = in_time(module.call_tool(&bert, "set_display", input)).await;
    assert_eq!(hidden.unwrap()["hidden"], true);
    saving.commit().await.unwrap();
}

/// Each of these changes access itself, so it holds access alone from the start.
#[tokio::test]
async fn two_that_change_access_at_once_both_succeed() {
    let (_db, ctx, [anna, bert], _) = exporting().await;
    let clubs = [club(&ctx, &anna).await, club(&ctx, &bert).await];
    let module = Calendar::default();
    module.start(ctx.clone()).await.unwrap();
    let (anna, bert) = (call(anna), call(bert));
    for round in 0..5 {
        let import = |club: Uuid| {
            let ical = PICKUP.replace("UID:", &format!("UID:{round}-"));
            json!({"calendar": format!("stube:calendar:added:{club}"), "ical": ical, "dry_run": false})
        };
        let name = json!({"name": format!("New {round}")});
        let done = in_time(Box::pin(async {
            tokio::join!(
                module.call_tool(&anna, "import_events", import(clubs[0])),
                module.call_tool(&bert, "import_events", import(clubs[1])),
                module.call_tool(&anna, "create_calendar", name.clone()),
                module.call_tool(&anna, "create_calendar", name.clone()),
            )
        }))
        .await;
        for done in [done.0, done.1, done.2, done.3] {
            done.unwrap();
        }
    }
}
