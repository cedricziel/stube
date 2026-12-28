//! The setup file of a device, used against the real calendar and contacts routes as the
//! device would.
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
        ],
        &[("STUBE_SERVER__PUBLIC_URL", HOME)],
    )
    .await;
    household::enable(&f, f.home).await;
    f
}

/// The link's token.
fn link(f: &Fixture, apps: &[&str]) -> String {
    let token = f.web_token(HOME, "core:read core:write");
    let made = f.rest(
        &token,
        "POST",
        "/api/v1/me/device-setups",
        Some(json!({ "name": "iPhone", "apps": apps })),
    );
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

/// The link for `DAVx5`, taken apart as that app does.
struct Android {
    page: String,
    login: String,
}

impl Android {
    fn new(f: &Fixture, apps: &[&str]) -> Self {
        let answer = submit(f, &format!("token={}&to=davx5", link(f, apps)));
        assert_eq!(answer.status, 200, "{}", answer.text);
        assert_eq!(answer.headers["cache-control"], "no-store");
        assert!(!answer.text.contains("davx5://"), "any app may claim it");
        let (_, after) = answer.text.split_once("href=\"intent://").unwrap();
        let (login, rest) = after.split_once('"').unwrap().0.split_once('@').unwrap();
        assert_eq!(
            rest,
            "home.example/#Intent;scheme=davx5;package=at.bitfire.davdroid;end"
        );
        assert_eq!(login.split(':').count(), 2);
        assert_eq!(answer.text.matches(login).count(), 1);
        let login = login.to_owned();
        Self {
            page: answer.text,
            login,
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
