//! Account security, setting up Stube and linking a sign-in, in each language.

use time::OffsetDateTime;
use time::macros::format_description;

use super::Message;

/// The page Account security, and the answers to its forms.
#[derive(Debug)]
pub(in crate::pages) struct Security {
    pub(in crate::pages) title: &'static str,
    pub(in crate::pages) intro: &'static str,
    /// An account without any sign-in method yet, with or without passkeys on offer.
    pub(in crate::pages) new_account: fn(passkeys: bool) -> &'static str,
    /// An account that a recovery code or link opened.
    pub(in crate::pages) recovering: fn(passkeys: bool) -> &'static str,
    pub(in crate::pages) no_passkeys: &'static str,
    pub(in crate::pages) possibly_copied: &'static str,
    pub(in crate::pages) time: fn(OffsetDateTime) -> String,
    pub(in crate::pages) passkey_used: fn(added: &str, last: Option<&str>) -> String,
    pub(in crate::pages) remove: fn(name: &str) -> String,
    pub(in crate::pages) passkey_name_label: &'static str,
    pub(in crate::pages) add_passkey: &'static str,
    pub(in crate::pages) needs_javascript: &'static str,
    pub(in crate::pages) needs_domain: &'static str,
    pub(in crate::pages) change_password: &'static str,
    pub(in crate::pages) password_and_app: &'static str,
    pub(in crate::pages) always_both: &'static str,
    pub(in crate::pages) change_in_settings: &'static str,
    pub(in crate::pages) set_up_in_settings: &'static str,
    pub(in crate::pages) new_password: &'static str,
    pub(in crate::pages) save_password: &'static str,
    pub(in crate::pages) set_up_app: &'static str,
    pub(in crate::pages) linked_title: &'static str,
    pub(in crate::pages) linked_intro: &'static str,
    pub(in crate::pages) linked_on: fn(date: &str) -> String,
    pub(in crate::pages) unlink: fn(provider: &str) -> String,
    pub(in crate::pages) link: fn(provider: &str) -> String,
    pub(in crate::pages) codes_intro: &'static str,
    pub(in crate::pages) no_codes: &'static str,
    pub(in crate::pages) create_codes: &'static str,
    pub(in crate::pages) create_new_codes: &'static str,
    pub(in crate::pages) sign_out: &'static str,
    pub(in crate::pages) sign_in_again: &'static str,
    pub(in crate::pages) method_first: Message,
    pub(in crate::pages) saved_sign_in: Message,
    pub(in crate::pages) passkey_name: &'static str,
    pub(in crate::pages) passkey_not_found: Message,
    pub(in crate::pages) only_passkey: &'static str,
    pub(in crate::pages) scan_again: &'static str,
    pub(in crate::pages) password_short: &'static str,
    pub(in crate::pages) password_long: &'static str,
    pub(in crate::pages) code_wrong: &'static str,
}

/// The first-run setup page.
#[derive(Debug)]
pub(in crate::pages) struct Setup {
    pub(in crate::pages) title: &'static str,
    pub(in crate::pages) resume: &'static str,
    pub(in crate::pages) first_account: &'static str,
    pub(in crate::pages) what_it_does: fn(passkeys: bool) -> &'static str,
    pub(in crate::pages) continue_hint: &'static str,
    pub(in crate::pages) household_name: &'static str,
    pub(in crate::pages) create: &'static str,
    pub(in crate::pages) invalid_link: &'static str,
    pub(in crate::pages) done: Message,
    pub(in crate::pages) household_invalid: &'static str,
    pub(in crate::pages) failed: &'static str,
}

/// Linking a sign-in from elsewhere. The sentence around the names is in pieces, because
/// the names are set in bold.
#[derive(Debug)]
pub(in crate::pages) struct Linking {
    pub(in crate::pages) at: &'static str,
    pub(in crate::pages) may_sign_in_as: &'static str,
    pub(in crate::pages) sentence_end: &'static str,
    pub(in crate::pages) expired: &'static str,
    pub(in crate::pages) gone: &'static str,
    pub(in crate::pages) linked_elsewhere: &'static str,
    pub(in crate::pages) only_sign_in: &'static str,
    pub(in crate::pages) not_linked: fn(label: &str, provider: &str) -> String,
}

fn iso_time(time: OffsetDateTime) -> String {
    let format = format_description!("[year]-[month]-[day] [hour]:[minute] UTC");
    time.format(format).unwrap_or_default()
}

fn german_time(time: OffsetDateTime) -> String {
    let format = format_description!("[day].[month].[year], [hour]:[minute] UTC");
    time.format(format).unwrap_or_default()
}

pub(super) const EN_SECURITY: Security = Security {
    title: "Account security",
    intro: "Manage how you sign in.",
    new_account: |passkeys| {
        if passkeys {
            "Add a passkey or a password with an authenticator now. Until you have one of them, you cannot sign in again."
        } else {
            "Add a password with an authenticator now. Until you have one of them, you cannot sign in again."
        }
    },
    recovering: |passkeys| {
        if passkeys {
            "You signed in to recover this account. Add a passkey or a password with an authenticator to continue. Removing passkeys and creating recovery codes open up after that."
        } else {
            "You signed in to recover this account. Add a password with an authenticator to continue. Removing passkeys and creating recovery codes open up after that."
        }
    },
    no_passkeys: "No passkeys yet.",
    possibly_copied: "Possibly copied: remove it",
    time: iso_time,
    passkey_used: |added, last| format!("Added {added} · last used {}", last.unwrap_or("never")),
    remove: |name| format!("Remove {name}"),
    passkey_name_label: "Name for a new passkey",
    add_passkey: "Add a passkey",
    needs_javascript: "Adding a passkey needs JavaScript.",
    needs_domain: "New passkeys need this Stube to be reached by a domain name. Use a password with an authenticator instead.",
    change_password: "Change password",
    password_and_app: "Password and authenticator",
    always_both: "A password always comes with an authenticator app.",
    change_in_settings: "Change password in Settings",
    set_up_in_settings: "Set up a password in Settings",
    new_password: "New password (12 to 128 characters)",
    save_password: "Save password",
    set_up_app: "Set up authenticator app",
    linked_title: "Linked sign-ins",
    linked_intro: "Sign in to Stube with an account you have somewhere else.",
    linked_on: |date| format!("Linked {date}"),
    unlink: |provider| format!("Unlink {provider}"),
    link: |provider| format!("Link {provider}"),
    codes_intro: "Recovery codes let you sign in when you lose your passkeys and authenticator. A new set replaces the old one.",
    no_codes: "You have no recovery codes. Without them, a lost passkey or authenticator can leave you locked out.",
    create_codes: "Create recovery codes",
    create_new_codes: "Create new recovery codes",
    sign_out: "Sign out",
    sign_in_again: "Sign in again to make this change.",
    method_first: (
        "Add a sign-in method first",
        "After signing in with a recovery code, add a passkey or a password first.",
    ),
    saved_sign_in: (
        "Saved",
        "Your new sign-in method was saved. Sign in with it to continue.",
    ),
    passkey_name: "Give the passkey a name of up to 100 characters.",
    passkey_not_found: (
        "Passkey not found",
        "That passkey does not exist or was already removed.",
    ),
    only_passkey: "This is your only way to sign in. Add another passkey or a password first.",
    scan_again: "This form has expired. Scan the new code and try again.",
    password_short: "Use at least 12 characters.",
    password_long: "Use at most 128 characters.",
    code_wrong: "That code does not match. Scan the new code and enter the number it shows.",
};

pub(super) const DE_SECURITY: Security = Security {
    title: "Kontosicherheit",
    intro: "Lege fest, wie du dich anmeldest.",
    new_account: |passkeys| {
        if passkeys {
            "Füge jetzt einen Passkey oder ein Passwort mit einer Authenticator-App hinzu. Solange du keins von beiden hast, kannst du dich nicht wieder anmelden."
        } else {
            "Füge jetzt ein Passwort mit einer Authenticator-App hinzu. Solange du keins hast, kannst du dich nicht wieder anmelden."
        }
    },
    recovering: |passkeys| {
        if passkeys {
            "Du hast dich angemeldet, um dieses Konto wiederherzustellen. Füge einen Passkey oder ein Passwort mit einer Authenticator-App hinzu, um weiterzumachen. Erst danach kannst du Passkeys entfernen und Wiederherstellungscodes erstellen."
        } else {
            "Du hast dich angemeldet, um dieses Konto wiederherzustellen. Füge ein Passwort mit einer Authenticator-App hinzu, um weiterzumachen. Erst danach kannst du Passkeys entfernen und Wiederherstellungscodes erstellen."
        }
    },
    no_passkeys: "Noch keine Passkeys.",
    possibly_copied: "Vielleicht kopiert: entferne ihn",
    time: german_time,
    passkey_used: |added, last| match last {
        Some(last) => format!("Hinzugefügt am {added} · zuletzt verwendet am {last}"),
        None => format!("Hinzugefügt am {added} · noch nie verwendet"),
    },
    remove: |name| format!("{name} entfernen"),
    passkey_name_label: "Name für einen neuen Passkey",
    add_passkey: "Passkey hinzufügen",
    needs_javascript: "Zum Hinzufügen eines Passkeys ist JavaScript nötig.",
    needs_domain: "Neue Passkeys gibt es nur, wenn dieses Stube unter einem Domainnamen erreichbar ist. Verwende stattdessen ein Passwort mit einer Authenticator-App.",
    change_password: "Passwort ändern",
    password_and_app: "Passwort und Authenticator-App",
    always_both: "Zu einem Passwort gehört immer eine Authenticator-App.",
    change_in_settings: "Passwort in den Einstellungen ändern",
    set_up_in_settings: "Passwort in den Einstellungen einrichten",
    new_password: "Neues Passwort (12 bis 128 Zeichen)",
    save_password: "Passwort speichern",
    set_up_app: "Authenticator-App einrichten",
    linked_title: "Verknüpfte Anmeldungen",
    linked_intro: "Melde dich bei Stube mit einem Konto an, das du anderswo hast.",
    linked_on: |date| format!("Verknüpft am {date}"),
    unlink: |provider| format!("Verknüpfung mit {provider} aufheben"),
    link: |provider| format!("{provider} verknüpfen"),
    codes_intro: "Mit Wiederherstellungscodes meldest du dich an, wenn du deine Passkeys und deine Authenticator-App verlierst. Neue Codes ersetzen die alten.",
    no_codes: "Du hast keine Wiederherstellungscodes. Ohne sie kommst du vielleicht nicht mehr in dein Konto, wenn du einen Passkey oder deine Authenticator-App verlierst.",
    create_codes: "Wiederherstellungscodes erstellen",
    create_new_codes: "Neue Wiederherstellungscodes erstellen",
    sign_out: "Abmelden",
    sign_in_again: "Melde dich noch einmal an, um das zu ändern.",
    method_first: (
        "Erst einen Weg zum Anmelden hinzufügen",
        "Nach dem Anmelden mit einem Wiederherstellungscode füge zuerst einen Passkey oder ein Passwort hinzu.",
    ),
    saved_sign_in: (
        "Gespeichert",
        "Dein neuer Weg zum Anmelden wurde gespeichert. Melde dich damit an, um weiterzumachen.",
    ),
    passkey_name: "Gib dem Passkey einen Namen mit höchstens 100 Zeichen.",
    passkey_not_found: (
        "Passkey nicht gefunden",
        "Diesen Passkey gibt es nicht oder er wurde schon entfernt.",
    ),
    only_passkey: "Das ist dein einziger Weg zum Anmelden. Füge zuerst einen weiteren Passkey oder ein Passwort hinzu.",
    scan_again: "Dieses Formular ist abgelaufen. Scanne den neuen Code und versuche es noch einmal.",
    password_short: "Nimm mindestens 12 Zeichen.",
    password_long: "Nimm höchstens 128 Zeichen.",
    code_wrong: "Dieser Code stimmt nicht. Scanne den neuen Code und gib die Zahl ein, die die App dann zeigt.",
};

pub(super) const DE_FORMAL_SECURITY: Security = Security {
    intro: "Legen Sie fest, wie Sie sich anmelden.",
    new_account: |passkeys| {
        if passkeys {
            "Fügen Sie jetzt einen Passkey oder ein Passwort mit einer Authenticator-App hinzu. Solange Sie keins von beiden haben, können Sie sich nicht wieder anmelden."
        } else {
            "Fügen Sie jetzt ein Passwort mit einer Authenticator-App hinzu. Solange Sie keins haben, können Sie sich nicht wieder anmelden."
        }
    },
    recovering: |passkeys| {
        if passkeys {
            "Sie haben sich angemeldet, um dieses Konto wiederherzustellen. Fügen Sie einen Passkey oder ein Passwort mit einer Authenticator-App hinzu, um weiterzumachen. Erst danach können Sie Passkeys entfernen und Wiederherstellungscodes erstellen."
        } else {
            "Sie haben sich angemeldet, um dieses Konto wiederherzustellen. Fügen Sie ein Passwort mit einer Authenticator-App hinzu, um weiterzumachen. Erst danach können Sie Passkeys entfernen und Wiederherstellungscodes erstellen."
        }
    },
    possibly_copied: "Vielleicht kopiert: Entfernen Sie ihn",
    needs_domain: "Neue Passkeys gibt es nur, wenn dieses Stube unter einem Domainnamen erreichbar ist. Verwenden Sie stattdessen ein Passwort mit einer Authenticator-App.",
    linked_intro: "Melden Sie sich bei Stube mit einem Konto an, das Sie anderswo haben.",
    codes_intro: "Mit Wiederherstellungscodes melden Sie sich an, wenn Sie Ihre Passkeys und Ihre Authenticator-App verlieren. Neue Codes ersetzen die alten.",
    no_codes: "Sie haben keine Wiederherstellungscodes. Ohne sie kommen Sie vielleicht nicht mehr in Ihr Konto, wenn Sie einen Passkey oder Ihre Authenticator-App verlieren.",
    sign_in_again: "Melden Sie sich noch einmal an, um das zu ändern.",
    method_first: (
        "Erst einen Weg zum Anmelden hinzufügen",
        "Nach dem Anmelden mit einem Wiederherstellungscode fügen Sie zuerst einen Passkey oder ein Passwort hinzu.",
    ),
    saved_sign_in: (
        "Gespeichert",
        "Ihr neuer Weg zum Anmelden wurde gespeichert. Melden Sie sich damit an, um weiterzumachen.",
    ),
    passkey_name: "Geben Sie dem Passkey einen Namen mit höchstens 100 Zeichen.",
    only_passkey: "Das ist Ihr einziger Weg zum Anmelden. Fügen Sie zuerst einen weiteren Passkey oder ein Passwort hinzu.",
    scan_again: "Dieses Formular ist abgelaufen. Scannen Sie den neuen Code und versuchen Sie es noch einmal.",
    password_short: "Verwenden Sie mindestens 12 Zeichen.",
    password_long: "Verwenden Sie höchstens 128 Zeichen.",
    code_wrong: "Dieser Code stimmt nicht. Scannen Sie den neuen Code und geben Sie die Zahl ein, die die App dann zeigt.",
    ..DE_SECURITY
};

pub(super) const EN_SETUP: Setup = Setup {
    title: "Set up Stube",
    resume: "The first account exists but cannot sign in yet.",
    first_account: "Create the first account for this Stube.",
    what_it_does: |passkeys| {
        if passkeys {
            "It administers this Stube and owns the first household. Next you add a passkey or a password."
        } else {
            "It administers this Stube and owns the first household. Next you add a password."
        }
    },
    continue_hint: "Continue to add a way to sign in.",
    household_name: "Household name",
    create: "Create account",
    invalid_link: "This setup link is not valid. Use the link from the server log or the setup-token file.",
    done: (
        "Setup is already done",
        "This Stube is set up. Sign in instead.",
    ),
    household_invalid: "Enter a household name (up to 200 characters).",
    failed: "That did not work. Check the fields and try again.",
};

pub(super) const DE_SETUP: Setup = Setup {
    title: "Stube einrichten",
    resume: "Das erste Konto gibt es schon, aber es kann sich noch nicht anmelden.",
    first_account: "Erstelle das erste Konto für dieses Stube.",
    what_it_does: |passkeys| {
        if passkeys {
            "Es verwaltet dieses Stube und leitet den ersten Haushalt. Als Nächstes fügst du einen Passkey oder ein Passwort hinzu."
        } else {
            "Es verwaltet dieses Stube und leitet den ersten Haushalt. Als Nächstes fügst du ein Passwort hinzu."
        }
    },
    continue_hint: "Mach weiter, um einen Weg zum Anmelden hinzuzufügen.",
    household_name: "Name des Haushalts",
    create: "Konto erstellen",
    invalid_link: "Dieser Einrichtungslink ist nicht gültig. Verwende den Link aus dem Serverprotokoll oder aus der Datei setup-token.",
    done: (
        "Die Einrichtung ist schon abgeschlossen",
        "Dieses Stube ist eingerichtet. Melde dich stattdessen an.",
    ),
    household_invalid: "Gib einen Namen für den Haushalt ein (höchstens 200 Zeichen).",
    failed: "Das hat nicht geklappt. Prüfe die Felder und versuche es noch einmal.",
};

pub(super) const DE_FORMAL_SETUP: Setup = Setup {
    first_account: "Erstellen Sie das erste Konto für dieses Stube.",
    what_it_does: |passkeys| {
        if passkeys {
            "Es verwaltet dieses Stube und leitet den ersten Haushalt. Als Nächstes fügen Sie einen Passkey oder ein Passwort hinzu."
        } else {
            "Es verwaltet dieses Stube und leitet den ersten Haushalt. Als Nächstes fügen Sie ein Passwort hinzu."
        }
    },
    continue_hint: "Machen Sie weiter, um einen Weg zum Anmelden hinzuzufügen.",
    invalid_link: "Dieser Einrichtungslink ist nicht gültig. Verwenden Sie den Link aus dem Serverprotokoll oder aus der Datei setup-token.",
    done: (
        "Die Einrichtung ist schon abgeschlossen",
        "Dieses Stube ist eingerichtet. Melden Sie sich stattdessen an.",
    ),
    household_invalid: "Geben Sie einen Namen für den Haushalt ein (höchstens 200 Zeichen).",
    failed: "Das hat nicht geklappt. Prüfen Sie die Felder und versuchen Sie es noch einmal.",
    ..DE_SETUP
};

pub(super) const EN_LINKING: Linking = Linking {
    at: "at",
    may_sign_in_as: "will be able to sign in to Stube as",
    sentence_end: ".",
    expired: "This form has expired. Start linking again under Account security.",
    gone: "That sign-in does not exist or was already removed.",
    linked_elsewhere: "That account is already linked to somebody else in this Stube.",
    only_sign_in: "This is your only way to sign in. Add a passkey or a password first.",
    not_linked: |label, provider| {
        format!(
            "No Stube account is linked to {label} at {provider}. Sign in another way, then link it under Account security."
        )
    },
};

pub(super) const DE_LINKING: Linking = Linking {
    at: "bei",
    may_sign_in_as: "kann sich dann bei Stube als",
    sentence_end: " anmelden.",
    expired: "Dieses Formular ist abgelaufen. Beginne die Verknüpfung unter „Kontosicherheit“ noch einmal.",
    gone: "Diese Anmeldung gibt es nicht oder sie wurde schon entfernt.",
    linked_elsewhere: "Dieses Konto ist in diesem Stube schon mit jemand anderem verknüpft.",
    only_sign_in: "Das ist dein einziger Weg zum Anmelden. Füge zuerst einen Passkey oder ein Passwort hinzu.",
    not_linked: |label, provider| {
        format!(
            "Kein Stube-Konto ist mit {label} bei {provider} verknüpft. Melde dich anders an und verknüpfe es dann unter „Kontosicherheit“."
        )
    },
};

pub(super) const DE_FORMAL_LINKING: Linking = Linking {
    expired: "Dieses Formular ist abgelaufen. Beginnen Sie die Verknüpfung unter „Kontosicherheit“ noch einmal.",
    only_sign_in: "Das ist Ihr einziger Weg zum Anmelden. Fügen Sie zuerst einen Passkey oder ein Passwort hinzu.",
    not_linked: |label, provider| {
        format!(
            "Kein Stube-Konto ist mit {label} bei {provider} verknüpft. Melden Sie sich anders an und verknüpfen Sie es dann unter „Kontosicherheit“."
        )
    },
    ..DE_LINKING
};
