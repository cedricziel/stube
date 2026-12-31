//! The setup file of a device, used against the real calendar, contacts and tasks routes as
//! the device would.
#![cfg(feature = "tasks")]
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "only the switch is used here")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::io;
use std::sync::{Arc, LazyLock, Mutex};

use base64::Engine as _;
use parity::{Fixture, Reply};
use serde_json::json;

const HOME: &str = "https://home.example";

/// The log of every server in this process.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

static LOG: LazyLock<Log> = LazyLock::new(|| {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .init();
    log
});

async fn home() -> Fixture {
    LazyLock::force(&LOG);
    let f = Fixture::with_modules_and_env(
        vec![
            Box::new(stube_calendar::Calendar::default()),
            Box::new(stube_contacts::Contacts::default()),
            Box::new(stube_tasks::Tasks::default()),
        ],
        &[("STUBE_SERVER__PUBLIC_URL", HOME)],
    )
    .await;
    household::enable_as(&f, f.home, &f.web_token(HOME, "core:read")).await;
    f
}

/// The link's token.
fn link(f: &Fixture, apps: &[&str]) -> String {
    setup_link(f, json!({ "name": "iPhone", "apps": apps }))
}

fn setup_link(f: &Fixture, body: serde_json::Value) -> String {
    let token = f.web_token(HOME, "core:read core:write");
    let made = f.rest(&token, "POST", "/api/v1/me/device-setups", Some(body));
    assert_eq!(made.status, 201, "{}", made.text);
    let url = made.body["url"].as_str().unwrap();
    url.strip_prefix("https://home.example/device-setup#")
        .unwrap()
        .to_owned()
}

fn redeem(f: &Fixture, token: &str) -> Reply {
    submit(f, &format!("token={token}"))
}

/// Sends the setup page's form.
fn submit(f: &Fixture, body: &str) -> Reply {
    let headers = [
        ("Origin", HOME.to_owned()),
        ("Content-Type", "application/x-www-form-urlencoded".into()),
        ("Content-Length", body.len().to_string()),
    ]
    .map(|(name, value)| (name.to_owned(), value));
    parity::request(&f.addr, "POST", "/device-setup", &headers, Some(body))
}

/// The setup file, read as the device reads it.
struct File(String);

impl File {
    fn new(f: &Fixture, apps: &[&str]) -> Self {
        let answer = redeem(f, &link(f, apps));
        assert_eq!(answer.status, 200, "{}", answer.text);
        Self(answer.text)
    }

    fn value(&self, key: &str) -> Option<&str> {
        let (_, after) = self.0.split_once(&format!("<key>{key}</key><string>"))?;
        after.split_once("</string>").map(|(value, _)| value)
    }

    /// The accounts, each as a file of its own.
    fn accounts(&self) -> Vec<Self> {
        let (_, content) = self.0.split_once("<key>PayloadContent</key>").unwrap();
        content
            .split("<dict>")
            .skip(1)
            .map(|account| Self(account.split_once("</dict>").unwrap().0.to_owned()))
            .collect()
    }

    /// Asks for `path`, or the account's principal, with the values of the `kind` account.
    fn ask(&self, f: &Fixture, kind: &str, path: Option<&str>) -> Reply {
        let value = |name: &str| self.value(&format!("{kind}{name}")).unwrap();
        assert_eq!(value("HostName"), "home.example");
        let login = format!("{}:{}", value("Username"), value("Password"));
        let login = base64::engine::general_purpose::STANDARD.encode(login);
        let principal = value("PrincipalURL").strip_prefix(HOME).unwrap();
        let headers = [
            ("Authorization".to_owned(), format!("Basic {login}")),
            ("Depth".to_owned(), "1".to_owned()),
        ];
        parity::request(
            &f.addr,
            "PROPFIND",
            path.unwrap_or(principal),
            &headers,
            None,
        )
    }
}

const ACCOUNTS: [(&str, &str, &[&str]); 2] = [
    (
        "CalDAV",
        "/dav/calendar/",
        &["/dav/calendar/household/", "/dav/calendar/private/"],
    ),
    (
        "CardDAV",
        "/dav/contacts/",
        &["/dav/contacts/household/", "/dav/contacts/private/"],
    ),
];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_file_signs_in_to_calendar_and_contacts() {
    let f = home().await;
    let file = File::new(&f, &["calendar", "contacts"]);

    for (kind, home, collections) in ACCOUNTS {
        let principal = file.ask(&f, kind, None);
        assert_eq!(principal.status, 207, "{}", principal.text);
        assert!(principal.text.contains("home-set"), "{}", principal.text);
        let listed = file.ask(&f, kind, Some(home));
        for collection in collections {
            assert!(listed.text.contains(collection), "{}", listed.text);
            let found = file.ask(&f, kind, Some(collection));
            assert_eq!(found.status, 207, "{}", found.text);
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn contacts_alone_opens_no_calendar() {
    let f = home().await;
    let file = File::new(&f, &["contacts"]);

    assert_eq!(file.value("CalDAVPassword"), None);
    assert_eq!(file.ask(&f, "CardDAV", None).status, 207);
    let refused = file.ask(&f, "CardDAV", Some("/dav/calendar/household/"));
    assert_eq!(refused.status, 403);
    f.stop().await;
}

const TASKS: &str = "/dav/tasks/";
const TASKS_PRIVATE: &str = "/dav/tasks/private/";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn setup_adds_the_tasks_account() {
    let f = home().await;
    let file = File::new(&f, &["calendar", "contacts", "tasks"]);

    let accounts = file.accounts();
    let [calendar, _, tasks] = &accounts[..] else {
        panic!("{} accounts", accounts.len());
    };
    let named = tasks.value("CalDAVAccountDescription").unwrap();
    assert!(named.starts_with("Tasks · "), "{named}");
    assert_ne!(
        calendar.value("PayloadUUID").unwrap(),
        tasks.value("PayloadUUID").unwrap()
    );
    let principal = tasks.ask(&f, "CalDAV", None);
    assert_eq!(principal.status, 207, "{}", principal.text);
    assert!(principal.text.contains("home-set") && principal.text.contains(TASKS));
    let lists = tasks.ask(&f, "CalDAV", Some(TASKS));
    assert!(lists.text.contains(TASKS_PRIVATE), "{}", lists.text);
    assert_eq!(tasks.ask(&f, "CalDAV", Some(TASKS_PRIVATE)).status, 207);
    let events = calendar.ask(&f, "CalDAV", Some("/dav/calendar/private/"));
    assert_eq!(events.status, 207, "{}", events.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_setup_without_tasks_opens_no_list() {
    let f = home().await;
    let without = File::new(&f, &["calendar"]);
    assert_eq!(without.accounts().len(), 1);
    assert_eq!(without.ask(&f, "CalDAV", Some(TASKS)).status, 403);

    let only = File::new(&f, &["tasks"]);
    assert_eq!(only.ask(&f, "CalDAV", None).status, 207);
    let events = only.ask(&f, "CalDAV", Some("/dav/calendar/private/"));
    assert_eq!(events.status, 403);

    f.leave_home(f.account).await;
    assert_eq!(only.ask(&f, "CalDAV", Some(TASKS_PRIVATE)).status, 401);
    f.stop().await;
}

/// Apple replaces an installed profile that has the same identifier, and its accounts with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_tasks_replaces_the_installed_file() {
    let f = home().await;
    let installed = File::new(&f, &["calendar", "contacts"]);
    // One that no device used would end with the new link.
    assert_eq!(installed.ask(&f, "CalDAV", None).status, 207);
    let token = f.web_token(HOME, "core:read core:write");
    let listed = f.rest(&token, "GET", "/api/v1/me/app-passwords", None);
    let old = &listed.body["items"][0]["id"];

    let link = setup_link(
        &f,
        json!({ "name": "iPhone", "apps": ["calendar", "contacts", "tasks"], "replaces": [old] }),
    );
    let new = File(redeem(&f, &link).text);

    let last = |file: &File, key: &str| {
        let part = file.0.rsplit_once(&format!("<key>{key}</key><string>"));
        part.unwrap()
            .1
            .split_once("</string>")
            .unwrap()
            .0
            .to_owned()
    };
    let profile = |file: &File| {
        let (before, _) = file.0.split_once("<key>PayloadContent</key>").unwrap();
        last(&File(before.to_owned()), "PayloadIdentifier")
    };
    assert_eq!(profile(&installed), profile(&new));
    let ids = |file: &File| -> Vec<String> {
        let accounts = file.accounts();
        accounts.iter().map(|a| last(a, "PayloadUUID")).collect()
    };
    let (before, after) = (ids(&installed), ids(&new));
    assert_eq!(before, after[..2]);
    assert_eq!(after.len(), 3);

    // What is on the device works until the new file does.
    assert_eq!(installed.ask(&f, "CalDAV", None).status, 207);
    assert_eq!(new.ask(&f, "CalDAV", None).status, 207);
    assert_eq!(installed.ask(&f, "CalDAV", None).status, 401);
    f.stop().await;
}

/// The link for `DAVx5`, taken apart as that app does.
struct Android {
    page: String,
    login: String,
    /// Where each account starts.
    paths: Vec<String>,
}

impl Android {
    fn new(f: &Fixture, apps: &[&str]) -> Self {
        let answer = submit(f, &format!("token={}&to=davx5", link(f, apps)));
        assert_eq!(answer.status, 200, "{}", answer.text);
        assert_eq!(answer.headers["cache-control"], "no-store");
        assert!(!answer.text.contains("davx5://"), "any app may claim it");
        let (mut logins, paths): (Vec<_>, Vec<_>) = answer
            .text
            .split("href=\"intent://")
            .skip(1)
            .map(|link| {
                let (login, rest) = link.split_once('"').unwrap().0.split_once('@').unwrap();
                let path = rest
                    .strip_prefix("home.example")
                    .unwrap()
                    .strip_suffix("#Intent;scheme=davx5;package=at.bitfire.davdroid;end")
                    .unwrap();
                (login.to_owned(), path.to_owned())
            })
            .unzip();
        assert_eq!(answer.text.matches(&logins[0]).count(), paths.len());
        logins.dedup();
        assert_eq!(logins.len(), 1);
        let login = logins.remove(0);
        assert_eq!(login.split(':').count(), 2);
        Self {
            login,
            page: answer.text,
            paths,
        }
    }

    fn ask(&self, f: &Fixture, path: &str) -> Reply {
        let login = base64::engine::general_purpose::STANDARD.encode(&self.login);
        let headers = [
            ("Authorization".to_owned(), format!("Basic {login}")),
            ("Depth".to_owned(), "1".to_owned()),
        ];
        parity::request(&f.addr, "PROPFIND", path, &headers, None)
    }

    /// Follows `/.well-known/<service>` to the app's address and asks there.
    fn discover(&self, f: &Fixture, service: &str) -> Reply {
        assert_ne!(self.ask(f, "/").status, 207);
        let moved = self.ask(f, &format!("/.well-known/{service}"));
        assert_eq!(moved.status, 301);
        let to = moved.headers["location"].as_str();
        self.ask(f, to.strip_prefix(HOME).unwrap_or(to))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_link_finds_both_apps() {
    let f = home().await;
    let android = Android::new(&f, &["calendar", "contacts"]);

    assert!(android.page.contains("DAVx5"));
    assert!(
        android
            .page
            .contains("such as <b>Private</b> and <b>Household</b>")
    );
    assert!(!android.page.contains("Tasks.org"));
    assert_eq!(android.paths, ["/"]);
    for (service, principal, (_, _, collections)) in [
        ("caldav", "/dav/calendar/me/", ACCOUNTS[0]),
        ("carddav", "/dav/contacts/me/", ACCOUNTS[1]),
    ] {
        let root = android.discover(&f, service);
        assert_eq!(root.status, 207, "{}", root.text);
        assert!(root.text.contains(principal), "{}", root.text);
        let own = android.ask(&f, principal);
        assert!(own.text.contains("home-set"), "{}", own.text);
        for collection in collections {
            assert!(root.text.contains(collection), "{}", root.text);
            let found = android.ask(&f, collection);
            assert_eq!(found.status, 207, "{}", found.text);
        }
    }
    f.stop().await;
}

/// `DAVx5` asks the address of a link before it follows `/.well-known/caldav`, which leads to
/// Calendar.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_link_finds_the_tasks() {
    let f = home().await;
    let android = Android::new(&f, &["calendar", "contacts", "tasks"]);

    assert_eq!(android.paths, ["/", TASKS]);
    assert!(
        android
            .page
            .contains("Open DAVx5 for Calendar and Contacts")
    );
    assert!(android.page.contains("Open DAVx5 for Tasks"));
    assert!(
        android
            .page
            .contains("They appear in the app <b>Tasks.org</b>")
    );
    assert!(android.page.contains("opens Calendar, Contacts and Tasks"));
    let found = android.ask(&f, TASKS);
    assert_eq!(found.status, 207, "{}", found.text);
    assert!(found.text.contains("/dav/tasks/me/"), "{}", found.text);
    assert!(found.text.contains(TASKS_PRIVATE), "{}", found.text);
    assert_eq!(android.discover(&f, "caldav").status, 207);

    let only = Android::new(&f, &["tasks"]);
    assert_eq!(only.paths, [TASKS]);
    assert_eq!(only.ask(&f, TASKS).status, 207);
    assert_eq!(only.discover(&f, "caldav").status, 403);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_alone_finds_no_contacts() {
    let f = home().await;
    let android = Android::new(&f, &["calendar"]);

    assert_eq!(android.discover(&f, "caldav").status, 207);
    assert_eq!(android.discover(&f, "carddav").status, 403);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leaving_the_household_ends_both() {
    let f = home().await;
    let file = File::new(&f, &["calendar", "contacts"]);

    f.leave_home(f.account).await;

    for (kind, _, collections) in ACCOUNTS {
        for collection in collections {
            let refused = file.ask(&f, kind, Some(collection));
            assert_eq!(refused.status, 401);
            assert!(!refused.text.contains(collection));
        }
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_secret_reaches_the_log() {
    let f = home().await;
    let token = link(&f, &["calendar", "contacts"]);
    let file = File(redeem(&f, &token).text);
    assert_eq!(redeem(&f, &token).status, 404);
    assert_eq!(file.ask(&f, "CalDAV", None).status, 207);
    f.stop().await;

    let log = String::from_utf8(LOG.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("requested again within a minute of its use"));
    for secret in [token.as_str(), file.value("CalDAVPassword").unwrap()] {
        assert!(!log.contains(secret));
    }
}
