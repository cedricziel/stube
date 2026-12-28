//! The configuration profile that adds calendar and contacts accounts to an iPhone, iPad
//! or Mac. Apple replaces an installed profile whose identifier is the same, so the
//! identifiers depend only on the server, the account, the household and the app.

use std::fmt::Write as _;

use sha2::{Digest as _, Sha256};
use url::{Host, Url};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{Protocol, Redeemed};

/// `text` as XML character data.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // XML 1.0 cannot hold these at all.
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The keys of a property list's dictionary.
#[derive(Default)]
struct Dict(Zeroizing<String>);

impl Dict {
    fn text(mut self, key: &str, value: &str) -> Self {
        let _ = writeln!(
            self.0,
            "<key>{key}</key><string>{}</string>",
            escaped(value)
        );
        self
    }

    fn number(mut self, key: &str, value: u16) -> Self {
        let _ = writeln!(self.0, "<key>{key}</key><integer>{value}</integer>");
        self
    }

    fn yes(mut self, key: &str) -> Self {
        let _ = writeln!(self.0, "<key>{key}</key><true/>");
        self
    }

    fn dicts(mut self, key: &str, values: &[Self]) -> Self {
        let _ = writeln!(self.0, "<key>{key}</key><array>");
        for value in values {
            let _ = writeln!(self.0, "<dict>\n{}</dict>", *value.0);
        }
        self.0.push_str("</array>\n");
        self
    }

    /// The keys every payload has.
    fn payload(self, kind: &str, id: Uuid, name: &str) -> Self {
        self.text("PayloadType", kind)
            .number("PayloadVersion", 1)
            .text("PayloadIdentifier", &format!("stube.device-setup.{id}"))
            .text("PayloadUUID", &id.to_string().to_uppercase())
            .text("PayloadDisplayName", name)
            .text("PayloadOrganization", "Stube")
    }
}

/// The profile that sets up `setup` at `public_url`.
pub(crate) fn profile(public_url: &Url, setup: &Redeemed) -> Zeroizing<String> {
    let account = &setup.account;
    let id = |part: &str| {
        let seed = [
            "stube-device-setup",
            public_url.as_str(),
            &account.account.to_string(),
            &account.household.to_string(),
            part,
        ]
        .join("\n");
        let hash: [u8; 32] = Sha256::digest(seed).into();
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&hash[..16]);
        Uuid::new_v8(bytes)
    };
    // Without the brackets that an IPv6 address has in a URL.
    let host = match public_url.host() {
        Some(Host::Ipv6(ip)) => ip.to_string(),
        host => host.map(|host| host.to_string()).unwrap_or_default(),
    };
    let accounts: Vec<Dict> = account
        .apps
        .iter()
        .map(|app| {
            let (kind, prefix) = match app.protocol {
                Protocol::CalDav => ("com.apple.caldav.account", "CalDAV"),
                Protocol::CardDav => ("com.apple.carddav.account", "CardDAV"),
            };
            let key = |name: &str| format!("{prefix}{name}");
            let name = format!("{} · {}", app.name, account.household_name);
            let mut principal = public_url.clone();
            principal.set_path(&format!("/dav/{}/me/", app.id));
            let mut dict = Dict::default()
                .payload(kind, id(&app.id), &name)
                .text(&key("AccountDescription"), &name)
                .text(&key("HostName"), &host)
                .yes(&key("UseSSL"))
                .text(&key("PrincipalURL"), principal.as_str())
                .text(&key("Username"), &account.username)
                .text(&key("Password"), &setup.password.value);
            if let Some(port) = public_url.port() {
                dict = dict.number(&key("Port"), port);
            }
            dict
        })
        .collect();
    let apps: Vec<&str> = account.apps.iter().map(|app| app.name.as_str()).collect();
    let dict = Dict::default()
        .payload(
            "Configuration",
            id("profile/"),
            &format!("Stube · {}", account.household_name),
        )
        .text(
            "PayloadDescription",
            &format!(
                "Adds {} of {} from {host}. Remove this profile to remove them again.",
                apps.join(" and "),
                account.household_name,
            ),
        )
        // macOS takes these accounts for a person, not for the whole computer.
        .text("PayloadScope", "User")
        .dicts("PayloadContent", &accounts);
    Zeroizing::new(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{}</dict>\n</plist>\n",
        *dict.0
    ))
}

#[cfg(test)]
mod tests {
    use quick_xml::events::Event;
    use stube_sdk::{AccountId, HouseholdId};
    use time::OffsetDateTime;

    use super::*;
    use crate::device_setup::{Account, DeviceApp};
    use crate::tokens::app_passwords::{AppPassword, CreatedAppPassword};

    const URL: &str = "https://home.example";

    fn setup(household_name: &str, apps: &[(&str, &str, Protocol)]) -> Redeemed {
        let household = HouseholdId::new();
        Redeemed {
            account: Account {
                account: AccountId::new(),
                username: "alice".into(),
                household,
                household_name: household_name.into(),
                device: "iPhone".into(),
                apps: apps
                    .iter()
                    .map(|(id, name, protocol)| DeviceApp::new(id, name, *protocol))
                    .collect(),
            },
            password: CreatedAppPassword {
                password: AppPassword {
                    id: Uuid::now_v7(),
                    prefix: "stube_app_abcd".into(),
                    name: "iPhone".into(),
                    household_id: household,
                    scopes: Vec::new(),
                    last_used_at: None,
                    created_at: OffsetDateTime::UNIX_EPOCH,
                },
                value: Zeroizing::new("stube_app_secret".into()),
            },
        }
    }

    const CALENDAR: (&str, &str, Protocol) = ("calendar", "Calendar", Protocol::CalDav);
    const CONTACTS: (&str, &str, Protocol) = ("contacts", "Contacts", Protocol::CardDav);

    /// Every key of the profile with its text, read by an XML parser.
    fn read(url: &str, setup: &Redeemed) -> Vec<(String, String)> {
        let xml = profile(&url.parse().unwrap(), setup);
        let mut reader = quick_xml::Reader::from_str(&xml);
        let (mut key, mut text, mut found) = (String::new(), String::new(), Vec::new());
        loop {
            match reader.read_event().unwrap() {
                Event::Start(_) => text.clear(),
                Event::Text(part) => text.push_str(&part),
                Event::GeneralRef(name) => text.push_str(match &*name {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    other => panic!("&{other};"),
                }),
                Event::End(end) if end.name().as_ref() == "key" => key = text.clone(),
                Event::End(end) if matches!(end.name().as_ref(), "string" | "integer") => {
                    found.push((key.clone(), text.clone()));
                }
                Event::Empty(_) => found.push((key.clone(), "true".into())),
                Event::Eof => return found,
                _ => {}
            }
        }
    }

    fn values<'a>(found: &'a [(String, String)], key: &str) -> Vec<&'a str> {
        found
            .iter()
            .filter(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn escapes_names() {
        let name = "Tom & <Anna> \"Home\"";
        let mut setup = setup(name, &[CALENDAR]);

        let found = read(URL, &setup);
        assert_eq!(
            values(&found, "CalDAVAccountDescription"),
            [format!("Calendar · {name}")]
        );

        setup.account.household_name = "A\u{0}\u{1b}\u{ffff}B".into();
        assert_eq!(
            values(&read(URL, &setup), "CalDAVAccountDescription"),
            ["Calendar · AB"]
        );
    }

    #[test]
    fn keeps_its_identifiers() {
        let mut one = setup("Home", &[CALENDAR, CONTACTS]);
        let of = |url: &str, setup: &Redeemed| {
            let found = read(url, setup);
            let mut ids: Vec<String> = values(&found, "PayloadIdentifier")
                .into_iter()
                .chain(values(&found, "PayloadUUID"))
                .map(str::to_owned)
                .collect();
            ids.sort();
            ids
        };
        let first = of(URL, &one);
        let mut distinct = first.clone();
        distinct.dedup();
        assert_eq!(distinct.len(), 6);

        one.password.value = Zeroizing::new("stube_app_other".into());
        one.account.household_name = "Renamed".into();
        assert_eq!(of(URL, &one), first);

        let shares = |ids: Vec<String>| ids.iter().any(|id| first.contains(id));
        assert!(!shares(of("https://other.example", &one)));
        let household = one.account.household;
        one.account.household = HouseholdId::new();
        assert!(!shares(of(URL, &one)));
        one.account.household = household;
        one.account.account = AccountId::new();
        assert!(!shares(of(URL, &one)));
    }

    #[test]
    fn holds_only_chosen_apps() {
        let found = read(URL, &setup("Home", &[CONTACTS]));

        assert_eq!(
            values(&found, "PayloadType"),
            ["Configuration", "com.apple.carddav.account"]
        );
        assert!(!found.iter().any(|(key, _)| key.starts_with("CalDAV")));
        assert_eq!(
            values(&found, "CardDAVPrincipalURL"),
            ["https://home.example/dav/contacts/me/"]
        );
        assert_eq!(values(&found, "CardDAVUsername"), ["alice"]);
        assert_eq!(values(&found, "CardDAVPassword"), ["stube_app_secret"]);
        assert_eq!(values(&found, "CardDAVUseSSL"), ["true"]);
    }

    #[test]
    fn can_be_removed() {
        let found = read(URL, &setup("Home", &[CALENDAR, CONTACTS]));

        for key in [
            "PayloadRemovalDisallowed",
            "RemovalDate",
            "DurationUntilRemoval",
            "PayloadExpirationDate",
        ] {
            assert_eq!(values(&found, key), [""; 0], "{key}");
        }
    }

    #[test]
    fn names_an_unusual_port() {
        let setup = setup("Home", &[CALENDAR]);

        let found = read("https://home.example:8443", &setup);
        assert_eq!(values(&found, "CalDAVHostName"), ["home.example"]);
        assert_eq!(values(&found, "CalDAVPort"), ["8443"]);
        assert_eq!(
            values(&found, "CalDAVPrincipalURL"),
            ["https://home.example:8443/dav/calendar/me/"]
        );
        assert_eq!(values(&read(URL, &setup), "CalDAVPort"), [""; 0]);
    }

    #[test]
    fn names_an_ipv6_address_without_brackets() {
        let found = read("https://[2001:db8::1]", &setup("Home", &[CALENDAR]));

        assert_eq!(values(&found, "CalDAVHostName"), ["2001:db8::1"]);
        assert_eq!(
            values(&found, "CalDAVPrincipalURL"),
            ["https://[2001:db8::1]/dav/calendar/me/"]
        );
    }
}
