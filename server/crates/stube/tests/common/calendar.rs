//! A household with Calendar switched on.
use crate::parity::{Fixture, Reply};
use serde_json::Value;
use stube_sdk::{AccountId, db::sqlx};

pub(crate) async fn enabled() -> Fixture {
    let f = Fixture::with_modules(vec![Box::new(stube_calendar::Calendar::default())]).await;
    enable(&f, f.home).await;
    f
}

/// Switches Calendar on and waits until the server knows it. The fixture's account asks for
/// that, so it must belong to the household already.
pub(crate) async fn enable(f: &Fixture, household: stube_sdk::HouseholdId) {
    let token = f.token("user", "core:read", "/api", household);
    enable_as(f, household, &token).await;
}

/// [`enable`] for a server with a public address of its own, which takes only tokens that
/// name it. `token` lets a member of the household read (`core:read`).
pub(crate) async fn enable_as(f: &Fixture, household: stube_sdk::HouseholdId, token: &str) {
    use stube_sdk::{TxScope, TxSource};
    let mut tx = stube_db::ModuleTxSource::new(f.db().clone(), "calendar")
        .unwrap()
        .begin(&TxScope::for_job(household, "calendar.test"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO core.household_modules(household_id,module_id,enabled,updated_by) VALUES($1,'calendar',true,$2)").bind(household).bind(f.account).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    // The server keeps for 5 seconds what a job asked before this, and a real switch would
    // have told it. Search jobs ask every five minutes.
    let mut tries = 0;
    loop {
        let modules = f.rest(token, "GET", "/api/v1/household/modules", None);
        assert_eq!(modules.status, 200, "{}", modules.text);
        // For a member who may not switch modules, one that is off is not in the list at all.
        let items = modules.body["items"].as_array().unwrap();
        let on = |item: &Value| item["id"] == "calendar" && item["enabled"] == true;
        if items.iter().any(on) {
            return;
        }
        tries += 1;
        assert!(tries < 120, "the server never saw that Calendar is on");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Makes the account a guest who never had a private calendar.
pub(crate) async fn demote(f: &Fixture, account: AccountId) {
    let pool = f.admin_pool().await;
    sqlx::query("DELETE FROM m_calendar.calendars WHERE account_id=$1")
        .bind(account)
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role='guest' WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A member's session, and an agent acting for the same person.
pub(crate) fn callers(f: &Fixture) -> (String, String) {
    let scopes = "core:read calendar:read calendar:write";
    (
        f.token("user", scopes, "/api", f.home),
        f.token("agent", scopes, "/mcp", f.home),
    )
}

/// The household's shared calendar, as its member sees it.
pub(crate) fn shared_id(f: &Fixture) -> String {
    let token = f.token("user", "calendar:read", "/api", f.home);
    let listed = f.rest(&token, "GET", "/api/calendar/v1/calendars", None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    let shared = items.iter().find(|item| item["kind"] == "shared").unwrap();
    shared["id"].as_str().unwrap().to_owned()
}

pub(crate) const MARCH: [(&str, &str); 3] = [
    ("from", "2027-03-01"),
    ("to", "2027-04-01"),
    ("time_zone", "Europe/Berlin"),
];

/// The same question through REST and MCP, with one answer.
pub(crate) fn occurrences(
    f: &Fixture,
    (rest, agent): &(String, String),
    query: &[(&str, &str)],
) -> Reply {
    let line: Vec<_> = query
        .iter()
        .map(|(name, value)| format!("{name}={}", value.replace('+', "%2B")))
        .collect();
    let path = format!("/api/calendar/v1/occurrences?{}", line.join("&"));
    let shown = f.rest(rest, "GET", &path, None);
    let input = query
        .iter()
        .map(|(name, value)| {
            let number = value.parse::<u32>().ok().filter(|_| *name == "limit");
            let value = match *value {
                "true" | "false" => (*value == "true").into(),
                value => number.map_or_else(|| value.into(), Into::into),
            };
            ((*name).to_owned(), value)
        })
        .collect::<serde_json::Map<_, _>>();
    let tool = f.mcp_call(agent, "calendar_list_occurrences", &input.into());
    if shown.status == 200 {
        // Each cursor is sealed on its own.
        let plain = |body: &Value| {
            let mut body = body.clone();
            body["next_cursor"] = body["next_cursor"].is_string().into();
            body
        };
        assert_eq!(
            plain(tool.structured()),
            plain(&shown.body),
            "{}",
            tool.text
        );
    } else {
        assert!(tool.text.contains(shown.problem()), "{}", tool.text);
    }
    shown
}
