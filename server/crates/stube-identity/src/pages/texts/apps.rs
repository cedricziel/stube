//! The pages that say what an application may do and that set up a device, in each
//! language. A [`DeviceSetup`] text with markup is set as it is.

use super::Message;

/// The page that asks whether an application may have access.
#[derive(Debug)]
pub(in crate::pages) struct Consent {
    pub(in crate::pages) title: &'static str,
    pub(in crate::pages) question: fn(client: &str) -> String,
    pub(in crate::pages) unverified: &'static str,
    pub(in crate::pages) wants_access_as: &'static str,
    pub(in crate::pages) in_household: &'static str,
    pub(in crate::pages) in_chosen_household: &'static str,
    pub(in crate::pages) returns_you_to: &'static str,
    pub(in crate::pages) cannot_verify: &'static str,
    pub(in crate::pages) will_be_able: &'static str,
    pub(in crate::pages) household_heading: fn(household: &str) -> String,
    pub(in crate::pages) approved_before: &'static str,
    pub(in crate::pages) allow: &'static str,
    pub(in crate::pages) deny: &'static str,
    /// Changing and deleting, viewing only, and the sign-in itself.
    pub(in crate::pages) groups: [&'static str; 3],
    pub(in crate::pages) who_you_are: &'static str,
    pub(in crate::pages) name_and_username: &'static str,
    pub(in crate::pages) email: &'static str,
    pub(in crate::pages) stay_signed_in: &'static str,
    pub(in crate::pages) upload: &'static str,
    pub(in crate::pages) administer_household: &'static str,
    pub(in crate::pages) administer_stube: &'static str,
    /// The core has no module name: its own line, with the examples after the verb.
    pub(in crate::pages) see_core: fn(changes: bool) -> &'static str,
    pub(in crate::pages) see: fn(area: &str, changes: bool) -> String,
    pub(in crate::pages) instance_admin_note: &'static str,
    pub(in crate::pages) household_admin_note: &'static str,
    pub(in crate::pages) some_households_admin_note: &'static str,
    pub(in crate::pages) failed: &'static str,
    pub(in crate::pages) incomplete: &'static str,
    pub(in crate::pages) expired: &'static str,
}

/// The pages behind a link that sets up a device.
#[derive(Debug)]
pub(in crate::pages) struct DeviceSetup {
    pub(in crate::pages) title: &'static str,
    pub(in crate::pages) android_title: &'static str,
    pub(in crate::pages) needs_javascript: &'static str,
    pub(in crate::pages) checking: &'static str,
    pub(in crate::pages) try_again: &'static str,
    pub(in crate::pages) missing: &'static str,
    pub(in crate::pages) dead: &'static str,
    pub(in crate::pages) used: &'static str,
    pub(in crate::pages) adds: &'static str,
    pub(in crate::pages) of: &'static str,
    pub(in crate::pages) to_own_apps: &'static str,
    pub(in crate::pages) server: &'static str,
    pub(in crate::pages) account: &'static str,
    pub(in crate::pages) device: &'static str,
    /// Around the names of the apps.
    pub(in crate::pages) check_account: (&'static str, &'static str),
    /// Around the names of the apps.
    pub(in crate::pages) added_by_hand: (&'static str, &'static str),
    pub(in crate::pages) on_phone: &'static str,
    pub(in crate::pages) phone_steps: [&'static str; 3],
    pub(in crate::pages) on_mac: &'static str,
    pub(in crate::pages) mac_steps: [&'static str; 2],
    /// Around the names of the apps.
    pub(in crate::pages) mac_delete: (&'static str, &'static str),
    pub(in crate::pages) on_android: &'static str,
    pub(in crate::pages) android_first: &'static str,
    /// Around the names of the apps.
    pub(in crate::pages) tasks_org: (&'static str, &'static str),
    pub(in crate::pages) android_continue: &'static str,
    pub(in crate::pages) unsigned: &'static str,
    pub(in crate::pages) download: &'static str,
    pub(in crate::pages) continue_davx5: &'static str,
    pub(in crate::pages) no_file: &'static str,
    pub(in crate::pages) no_page: &'static str,
    pub(in crate::pages) next_page: &'static str,
    pub(in crate::pages) file_on_its_way: &'static str,
    pub(in crate::pages) unreachable: &'static str,
    /// Between the last two names of a list.
    pub(in crate::pages) and: &'static str,
    pub(in crate::pages) remove_heading: &'static str,
    pub(in crate::pages) remove_profile: &'static str,
    pub(in crate::pages) remove_davx5: &'static str,
    pub(in crate::pages) remove_effect: &'static str,
    pub(in crate::pages) buttons_open: fn(several: bool) -> &'static str,
    pub(in crate::pages) open_davx5: &'static str,
    pub(in crate::pages) open_davx5_for: fn(apps: &str) -> String,
    pub(in crate::pages) finish_adding: &'static str,
    pub(in crate::pages) come_back: &'static str,
    pub(in crate::pages) another_name: &'static str,
    /// Around the names of the apps, then what follows `Tasks.org`.
    pub(in crate::pages) own_lists: (&'static str, &'static str, &'static str),
    pub(in crate::pages) select: &'static str,
    /// Followed by the names of the apps.
    pub(in crate::pages) close_page: fn(several: bool) -> &'static str,
    pub(in crate::pages) no_open_heading: &'static str,
    pub(in crate::pages) not_installed: &'static str,
    pub(in crate::pages) cannot_open: &'static str,
    pub(in crate::pages) dead_page: Message,
    pub(in crate::pages) failed_page: Message,
    pub(in crate::pages) dead_answer: &'static str,
    pub(in crate::pages) failed_answer: &'static str,
}

pub(super) const EN_CONSENT: Consent = Consent {
    title: "Allow access",
    question: |client| format!("Allow {client}?"),
    unverified: "(unverified)",
    wants_access_as: "wants access as",
    in_household: "in",
    in_chosen_household: "in the household you choose below",
    returns_you_to: "and returns you to",
    cannot_verify: "Stube cannot verify who runs this application. Continue only if you trust it.",
    will_be_able: "It will be able to:",
    household_heading: |household| format!("In {household}"),
    approved_before: "You approved this agent here before. Confirm again to continue.",
    allow: "Allow",
    deny: "Deny",
    groups: [
        "Can view, change and delete",
        "Can view only",
        "Your sign-in",
    ],
    who_you_are: "Confirm who you are",
    name_and_username: "See your name and username",
    email: "See your email address",
    stay_signed_in: "Stay signed in when you are not using it",
    upload: "Upload content to your household",
    administer_household: "Administer your household (core:admin)",
    administer_stube: "Administer this Stube (instance:admin)",
    see_core: |changes| {
        if changes {
            "See and change your account and household, such as members, activity and sharing"
        } else {
            "See your account and household, such as members, activity and sharing"
        }
    },
    see: |area, changes| {
        let verb = if changes { "See and change" } else { "See" };
        format!("{verb} your {area}")
    },
    instance_admin_note: "This application gets instance administration rights (instance:admin): it can manage every account and household on this Stube.",
    household_admin_note: "This application gets household administration rights (core:admin): it can manage members, invitations and settings.",
    some_households_admin_note: "In a household where you are an owner or admin, this application gets household administration rights (core:admin): it can manage members, invitations and settings. Elsewhere it does not.",
    failed: "Authorization failed",
    incomplete: "The form was incomplete.",
    expired: "This request has expired. Return to the application and start again.",
};

pub(super) const DE_CONSENT: Consent = Consent {
    title: "Zugriff erlauben",
    question: |client| format!("{client} Zugriff erlauben?"),
    unverified: "(nicht geprüft)",
    wants_access_as: "möchte als",
    in_household: "in",
    in_chosen_household: "im Haushalt, den du unten wählst,",
    returns_you_to: "zugreifen und bringt dich danach zurück zu",
    cannot_verify: "Stube kann nicht prüfen, wer diese Anwendung betreibt. Mach nur weiter, wenn du ihr vertraust.",
    will_be_able: "Die Anwendung darf dann:",
    household_heading: |household| format!("In {household}"),
    approved_before: "Du hast diesen Agenten hier schon einmal erlaubt. Bestätige noch einmal, um weiterzumachen.",
    allow: "Erlauben",
    deny: "Ablehnen",
    groups: [
        "Darf ansehen, ändern und löschen",
        "Darf nur ansehen",
        "Deine Anmeldung",
    ],
    who_you_are: "Bestätigen, wer du bist",
    name_and_username: "Deinen Namen und Benutzernamen ansehen",
    email: "Deine E-Mail-Adresse ansehen",
    stay_signed_in: "Angemeldet bleiben, auch wenn du die Anwendung nicht benutzt",
    upload: "Inhalte in den Haushalt hochladen",
    administer_household: "Deinen Haushalt verwalten (core:admin)",
    administer_stube: "Dieses Stube verwalten (instance:admin)",
    see_core: |changes| {
        if changes {
            "Konto und Haushalt ansehen und ändern, etwa Mitglieder, Aktivität und Freigaben"
        } else {
            "Konto und Haushalt ansehen, etwa Mitglieder, Aktivität und Freigaben"
        }
    },
    see: |area, changes| {
        let verb = if changes {
            "ansehen und ändern"
        } else {
            "ansehen"
        };
        format!("{area} {verb}")
    },
    instance_admin_note: "Diese Anwendung bekommt Rechte zur Verwaltung der Instanz (instance:admin): Sie kann jedes Konto und jeden Haushalt in diesem Stube verwalten.",
    household_admin_note: "Diese Anwendung bekommt Rechte zur Verwaltung des Haushalts (core:admin): Sie kann Mitglieder, Einladungen und Einstellungen verwalten.",
    some_households_admin_note: "In einem Haushalt, in dem du Haushaltsleitung oder Admin bist, bekommt diese Anwendung Rechte zur Verwaltung des Haushalts (core:admin): Sie kann Mitglieder, Einladungen und Einstellungen verwalten. In anderen Haushalten nicht.",
    failed: "Freigabe fehlgeschlagen",
    incomplete: "Das Formular war unvollständig.",
    expired: "Diese Anfrage ist abgelaufen. Geh zurück zur Anwendung und beginne noch einmal.",
};

pub(super) const DE_FORMAL_CONSENT: Consent = Consent {
    in_chosen_household: "im Haushalt, den Sie unten wählen,",
    returns_you_to: "zugreifen und bringt Sie danach zurück zu",
    cannot_verify: "Stube kann nicht prüfen, wer diese Anwendung betreibt. Machen Sie nur weiter, wenn Sie ihr vertrauen.",
    approved_before: "Sie haben diesen Agenten hier schon einmal erlaubt. Bestätigen Sie noch einmal, um weiterzumachen.",
    groups: [
        "Darf ansehen, ändern und löschen",
        "Darf nur ansehen",
        "Ihre Anmeldung",
    ],
    who_you_are: "Bestätigen, wer Sie sind",
    name_and_username: "Ihren Namen und Benutzernamen ansehen",
    email: "Ihre E-Mail-Adresse ansehen",
    stay_signed_in: "Angemeldet bleiben, auch wenn Sie die Anwendung nicht benutzen",
    administer_household: "Ihren Haushalt verwalten (core:admin)",
    some_households_admin_note: "In einem Haushalt, in dem Sie Haushaltsleitung oder Admin sind, bekommt diese Anwendung Rechte zur Verwaltung des Haushalts (core:admin): Sie kann Mitglieder, Einladungen und Einstellungen verwalten. In anderen Haushalten nicht.",
    expired: "Diese Anfrage ist abgelaufen. Gehen Sie zurück zur Anwendung und beginnen Sie noch einmal.",
    ..DE_CONSENT
};

pub(super) const EN_DEVICE_SETUP: DeviceSetup = DeviceSetup {
    title: "Set up this device",
    android_title: "Continue in DAVx5",
    needs_javascript: "This page needs JavaScript. Turn it on, then open the link again.",
    checking: "Checking the link…",
    try_again: "Try again",
    missing: "<p>This page has no link anymore. Reloading it, or copying its address into another browser, leaves the link behind.</p>\n<p>Use Safari. Open the link again from Stube, or choose <b>Set up this device</b> there to make a new one.</p>",
    dead: "<p>This link does not work. A link works once and for 10 minutes. Open Stube and choose <b>Set up this device</b> to make a new one.</p>",
    used: "<p>This link is used up, so Stube has answered it. On an iPhone, iPad or Mac, look for the file in Settings or in Downloads.</p>\n<p>If nothing is there, open Stube and choose <b>Set up this device</b> again with the same device name.</p>",
    adds: "Adds",
    of: "of",
    to_own_apps: "to the device’s own apps.",
    server: "Server",
    account: "Account",
    device: "Device",
    check_account: (
        "Check that this account is yours. With someone else’s link, what you add to",
        "on this device goes to them.",
    ),
    added_by_hand: (
        "If you added",
        "of this household to the device by hand before, remove those accounts first. Otherwise you see everything twice.",
    ),
    on_phone: "On an iPhone or iPad",
    phone_steps: [
        "Use Safari. Tap <b>Download setup file</b>, then allow the download.",
        "Open Settings and tap the downloaded profile. If you do not see it, open General, then VPN &amp; Device Management.",
        "Tap Install. Do this within 8 minutes, or the device deletes the file.",
    ],
    on_mac: "On a Mac",
    mac_steps: [
        "Click <b>Download setup file</b> and open the file.",
        "Open System Settings, then General, then Device Management. Open the profile and install it.",
    ],
    mac_delete: (
        "Delete <code>stube.mobileconfig</code> from Downloads. It holds a password that opens",
        ".",
    ),
    on_android: "On Android",
    android_first: "Android needs an extra app for this. Install <b>DAVx5</b> first.",
    tasks_org: (
        "For",
        ", also install <b>Tasks.org</b>. DAVx5 syncs your lists, and Tasks.org shows them.",
    ),
    android_continue: "Tap <b>Continue with DAVx5</b>. The next page opens it with everything filled in.",
    unsigned: "The device calls the file unsigned, because a home server has no certificate that Apple knows. That is expected.",
    download: "Download setup file",
    continue_davx5: "Continue with DAVx5",
    no_file: "No file arrived",
    no_page: "No page opened",
    next_page: "The next page opens DAVx5.",
    file_on_its_way: "The file is on its way. Now follow the next step above.",
    unreachable: "Stube could not be reached. Check your connection.",
    and: "and",
    remove_heading: "To remove it later",
    remove_profile: "Remove the profile in the same place.",
    remove_davx5: "Remove the account in DAVx5.",
    remove_effect: "The accounts and their data then leave the device. To stop the device from syncing, disconnect it in Stube.",
    buttons_open: |several| {
        if several {
            "Each button opens DAVx5 with the server, your username and a password filled in. There are several because DAVx5 finds one calendar address in each account. Start with the first."
        } else {
            "The button opens DAVx5 with the server, your username and a password filled in."
        }
    },
    open_davx5: "Open DAVx5",
    open_davx5_for: |apps| format!("Open DAVx5 for {apps}"),
    finish_adding: "In DAVx5, tap Login and finish adding the account.",
    come_back: "Come back to this page and tap",
    another_name: ". Give this account another name.",
    own_lists: (
        "In the account for",
        ", select your lists under CalDAV and nothing under CardDAV. They appear in the app",
        ", so install it too. If they do not, open the settings of DAVx5 and choose it under Tasks app.",
    ),
    select: "Under CalDAV and CardDAV, select what you want on this device, such as <b>Private</b> and <b>Household</b>, and let the app sync.",
    close_page: |several| {
        if several {
            "Close this page. Its buttons hold a password that opens"
        } else {
            "Close this page. Its button holds a password that opens"
        }
    },
    no_open_heading: "If DAVx5 does not open",
    not_installed: "If it is not installed, your browser may show it in the app store. Install it, come back to this page and tap the button again. Do not reload this page: the link that made it is used up.",
    cannot_open: "If it is installed and nothing opens, your browser cannot open apps this way. Close this page. In Stube, choose <b>Connect a phone</b>, disconnect this device and follow <b>Connect by hand</b>.",
    dead_page: (
        "This link does not work",
        "A link works once and for 10 minutes. If you used it just now, the setup file is already in Settings or Downloads. Otherwise open Stube and choose Set up this device to make a new one.",
    ),
    failed_page: (
        "The device could not be set up",
        "Stube could not finish this right now. Go back to Stube and make a new link in a moment.",
    ),
    dead_answer: "This link does not work.",
    failed_answer: "Stube could not check this link right now.",
};

pub(super) const DE_DEVICE_SETUP: DeviceSetup = DeviceSetup {
    title: "Dieses Gerät einrichten",
    android_title: "Weiter in DAVx5",
    needs_javascript: "Diese Seite braucht JavaScript. Schalte es ein und öffne dann den Link noch einmal.",
    checking: "Der Link wird geprüft …",
    try_again: "Noch einmal versuchen",
    missing: "<p>Diese Seite hat keinen Link mehr. Wenn du sie neu lädst oder ihre Adresse in einen anderen Browser kopierst, geht der Link verloren.</p>\n<p>Nimm Safari. Öffne den Link noch einmal aus Stube oder wähle dort <b>Dieses Gerät einrichten</b>, um einen neuen zu erstellen.</p>",
    dead: "<p>Dieser Link funktioniert nicht. Ein Link gilt einmal und 10 Minuten lang. Öffne Stube und wähle <b>Dieses Gerät einrichten</b>, um einen neuen zu erstellen.</p>",
    used: "<p>Dieser Link ist verbraucht, Stube hat ihn also beantwortet. Auf iPhone, iPad oder Mac findest du die Datei in den Einstellungen oder unter Downloads.</p>\n<p>Ist dort nichts, öffne Stube und wähle noch einmal <b>Dieses Gerät einrichten</b>, mit demselben Gerätenamen.</p>",
    adds: "Fügt",
    of: "von",
    to_own_apps: "zu den eigenen Apps des Geräts hinzu.",
    server: "Server",
    account: "Konto",
    device: "Gerät",
    check_account: (
        "Prüfe, dass das dein Konto ist. Mit dem Link von jemand anderem landet bei dieser Person, was du auf diesem Gerät in",
        "einträgst.",
    ),
    added_by_hand: (
        "Hast du",
        "dieses Haushalts schon einmal von Hand auf dem Gerät hinzugefügt, dann entferne zuerst diese Konten. Sonst siehst du alles doppelt.",
    ),
    on_phone: "Auf iPhone oder iPad",
    phone_steps: [
        "Nimm Safari. Tippe auf <b>Einrichtungsdatei laden</b> und erlaube den Download.",
        "Öffne die Einstellungen und tippe auf das geladene Profil. Siehst du es nicht, öffne „Allgemein“ und dann „VPN und Geräteverwaltung“.",
        "Tippe auf „Installieren“. Mach das innerhalb von 8 Minuten, sonst löscht das Gerät die Datei.",
    ],
    on_mac: "Auf einem Mac",
    mac_steps: [
        "Klicke auf <b>Einrichtungsdatei laden</b> und öffne die Datei.",
        "Öffne die Systemeinstellungen, dann „Allgemein“ und „Geräteverwaltung“. Öffne das Profil und installiere es.",
    ],
    mac_delete: (
        "Lösche <code>stube.mobileconfig</code> aus den Downloads. Die Datei enthält ein Passwort, das Zugriff gibt auf:",
        ".",
    ),
    on_android: "Auf Android",
    android_first: "Android braucht dafür eine zusätzliche App. Installiere zuerst <b>DAVx5</b>.",
    tasks_org: (
        "Für",
        " installiere außerdem <b>Tasks.org</b>. DAVx5 gleicht deine Listen ab, und Tasks.org zeigt sie an.",
    ),
    android_continue: "Tippe auf <b>Weiter mit DAVx5</b>. Die nächste Seite öffnet die App, schon ausgefüllt.",
    unsigned: "Das Gerät nennt die Datei „nicht signiert“, weil ein Server zu Hause kein Zertifikat hat, das Apple kennt. Das ist zu erwarten.",
    download: "Einrichtungsdatei laden",
    continue_davx5: "Weiter mit DAVx5",
    no_file: "Keine Datei angekommen",
    no_page: "Keine Seite geöffnet",
    next_page: "Die nächste Seite öffnet DAVx5.",
    file_on_its_way: "Die Datei ist unterwegs. Folge jetzt dem nächsten Schritt oben.",
    unreachable: "Stube ist nicht erreichbar. Prüfe deine Verbindung.",
    and: "und",
    remove_heading: "Später entfernen",
    remove_profile: "Entferne das Profil an derselben Stelle.",
    remove_davx5: "Entferne das Konto in DAVx5.",
    remove_effect: "Die Konten und ihre Daten verschwinden dann vom Gerät. Damit das Gerät nicht mehr abgleicht, trenne es in Stube.",
    buttons_open: |several| {
        if several {
            "Jeder Knopf öffnet DAVx5 mit Server, Benutzername und Passwort schon ausgefüllt. Es sind mehrere, weil DAVx5 in jedem Konto nur eine Kalenderadresse findet. Fang mit dem ersten an."
        } else {
            "Der Knopf öffnet DAVx5 mit Server, Benutzername und Passwort schon ausgefüllt."
        }
    },
    open_davx5: "DAVx5 öffnen",
    open_davx5_for: |apps| format!("DAVx5 öffnen für {apps}"),
    finish_adding: "Tippe in DAVx5 auf „Anmelden“ und füge das Konto fertig hinzu.",
    come_back: "Komm auf diese Seite zurück und tippe auf",
    another_name: ". Gib diesem Konto einen anderen Namen.",
    own_lists: (
        "Wähle im Konto für",
        " unter CalDAV deine Listen und unter CardDAV nichts. Sie erscheinen in der App",
        ", also installiere sie auch. Erscheinen sie nicht, öffne die Einstellungen von DAVx5 und wähle sie unter „Aufgaben-App“.",
    ),
    select: "Wähle unter CalDAV und CardDAV, was du auf diesem Gerät haben möchtest, zum Beispiel <b>Private</b> und <b>Household</b>, und lass die App abgleichen.",
    close_page: |several| {
        if several {
            "Schließe diese Seite. Ihre Knöpfe enthalten ein Passwort, das Zugriff gibt auf:"
        } else {
            "Schließe diese Seite. Ihr Knopf enthält ein Passwort, das Zugriff gibt auf:"
        }
    },
    no_open_heading: "Wenn DAVx5 nicht aufgeht",
    not_installed: "Ist die App nicht installiert, zeigt dein Browser sie vielleicht im App-Store. Installiere sie, komm auf diese Seite zurück und tippe noch einmal auf den Knopf. Lade die Seite nicht neu: Der Link, der sie erzeugt hat, ist verbraucht.",
    cannot_open: "Ist sie installiert und nichts passiert, kann dein Browser Apps so nicht öffnen. Schließe diese Seite. Wähle in Stube <b>Handy verbinden</b>, trenne dieses Gerät und folge <b>Von Hand verbinden</b>.",
    dead_page: (
        "Dieser Link funktioniert nicht",
        "Ein Link gilt einmal und 10 Minuten lang. Hast du ihn gerade benutzt, liegt die Einrichtungsdatei schon in den Einstellungen oder in den Downloads. Sonst öffne Stube und wähle „Dieses Gerät einrichten“, um einen neuen zu erstellen.",
    ),
    failed_page: (
        "Das Gerät konnte nicht eingerichtet werden",
        "Stube konnte das gerade nicht abschließen. Geh zurück zu Stube und erstelle gleich einen neuen Link.",
    ),
    dead_answer: "Dieser Link funktioniert nicht.",
    failed_answer: "Stube konnte diesen Link gerade nicht prüfen.",
};

pub(super) const DE_FORMAL_DEVICE_SETUP: DeviceSetup = DeviceSetup {
    needs_javascript: "Diese Seite braucht JavaScript. Schalten Sie es ein und öffnen Sie dann den Link noch einmal.",
    missing: "<p>Diese Seite hat keinen Link mehr. Wenn Sie sie neu laden oder ihre Adresse in einen anderen Browser kopieren, geht der Link verloren.</p>\n<p>Verwenden Sie Safari. Öffnen Sie den Link noch einmal aus Stube oder wählen Sie dort <b>Dieses Gerät einrichten</b>, um einen neuen zu erstellen.</p>",
    dead: "<p>Dieser Link funktioniert nicht. Ein Link gilt einmal und 10 Minuten lang. Öffnen Sie Stube und wählen Sie <b>Dieses Gerät einrichten</b>, um einen neuen zu erstellen.</p>",
    used: "<p>Dieser Link ist verbraucht, Stube hat ihn also beantwortet. Auf iPhone, iPad oder Mac finden Sie die Datei in den Einstellungen oder unter Downloads.</p>\n<p>Ist dort nichts, öffnen Sie Stube und wählen Sie noch einmal <b>Dieses Gerät einrichten</b>, mit demselben Gerätenamen.</p>",
    check_account: (
        "Prüfen Sie, dass das Ihr Konto ist. Mit dem Link von jemand anderem landet bei dieser Person, was Sie auf diesem Gerät in",
        "eintragen.",
    ),
    added_by_hand: (
        "Haben Sie",
        "dieses Haushalts schon einmal von Hand auf dem Gerät hinzugefügt, dann entfernen Sie zuerst diese Konten. Sonst sehen Sie alles doppelt.",
    ),
    phone_steps: [
        "Verwenden Sie Safari. Tippen Sie auf <b>Einrichtungsdatei laden</b> und erlauben Sie den Download.",
        "Öffnen Sie die Einstellungen und tippen Sie auf das geladene Profil. Sehen Sie es nicht, öffnen Sie „Allgemein“ und dann „VPN und Geräteverwaltung“.",
        "Tippen Sie auf „Installieren“. Tun Sie das innerhalb von 8 Minuten, sonst löscht das Gerät die Datei.",
    ],
    mac_steps: [
        "Klicken Sie auf <b>Einrichtungsdatei laden</b> und öffnen Sie die Datei.",
        "Öffnen Sie die Systemeinstellungen, dann „Allgemein“ und „Geräteverwaltung“. Öffnen Sie das Profil und installieren Sie es.",
    ],
    mac_delete: (
        "Löschen Sie <code>stube.mobileconfig</code> aus den Downloads. Die Datei enthält ein Passwort, das Zugriff gibt auf:",
        ".",
    ),
    android_first: "Android braucht dafür eine zusätzliche App. Installieren Sie zuerst <b>DAVx5</b>.",
    tasks_org: (
        "Für",
        " installieren Sie außerdem <b>Tasks.org</b>. DAVx5 gleicht Ihre Listen ab, und Tasks.org zeigt sie an.",
    ),
    android_continue: "Tippen Sie auf <b>Weiter mit DAVx5</b>. Die nächste Seite öffnet die App, schon ausgefüllt.",
    file_on_its_way: "Die Datei ist unterwegs. Folgen Sie jetzt dem nächsten Schritt oben.",
    unreachable: "Stube ist nicht erreichbar. Prüfen Sie Ihre Verbindung.",
    remove_profile: "Entfernen Sie das Profil an derselben Stelle.",
    remove_davx5: "Entfernen Sie das Konto in DAVx5.",
    remove_effect: "Die Konten und ihre Daten verschwinden dann vom Gerät. Damit das Gerät nicht mehr abgleicht, trennen Sie es in Stube.",
    buttons_open: |several| {
        if several {
            "Jeder Knopf öffnet DAVx5 mit Server, Benutzername und Passwort schon ausgefüllt. Es sind mehrere, weil DAVx5 in jedem Konto nur eine Kalenderadresse findet. Fangen Sie mit dem ersten an."
        } else {
            "Der Knopf öffnet DAVx5 mit Server, Benutzername und Passwort schon ausgefüllt."
        }
    },
    finish_adding: "Tippen Sie in DAVx5 auf „Anmelden“ und fügen Sie das Konto fertig hinzu.",
    come_back: "Kommen Sie auf diese Seite zurück und tippen Sie auf",
    another_name: ". Geben Sie diesem Konto einen anderen Namen.",
    own_lists: (
        "Wählen Sie im Konto für",
        " unter CalDAV Ihre Listen und unter CardDAV nichts. Sie erscheinen in der App",
        ", also installieren Sie sie auch. Erscheinen sie nicht, öffnen Sie die Einstellungen von DAVx5 und wählen Sie sie unter „Aufgaben-App“.",
    ),
    select: "Wählen Sie unter CalDAV und CardDAV, was Sie auf diesem Gerät haben möchten, zum Beispiel <b>Private</b> und <b>Household</b>, und lassen Sie die App abgleichen.",
    close_page: |several| {
        if several {
            "Schließen Sie diese Seite. Ihre Knöpfe enthalten ein Passwort, das Zugriff gibt auf:"
        } else {
            "Schließen Sie diese Seite. Ihr Knopf enthält ein Passwort, das Zugriff gibt auf:"
        }
    },
    not_installed: "Ist die App nicht installiert, zeigt Ihr Browser sie vielleicht im App-Store. Installieren Sie sie, kommen Sie auf diese Seite zurück und tippen Sie noch einmal auf den Knopf. Laden Sie die Seite nicht neu: Der Link, der sie erzeugt hat, ist verbraucht.",
    cannot_open: "Ist sie installiert und nichts passiert, kann Ihr Browser Apps so nicht öffnen. Schließen Sie diese Seite. Wählen Sie in Stube <b>Handy verbinden</b>, trennen Sie dieses Gerät und folgen Sie <b>Von Hand verbinden</b>.",
    dead_page: (
        "Dieser Link funktioniert nicht",
        "Ein Link gilt einmal und 10 Minuten lang. Haben Sie ihn gerade benutzt, liegt die Einrichtungsdatei schon in den Einstellungen oder in den Downloads. Sonst öffnen Sie Stube und wählen Sie „Dieses Gerät einrichten“, um einen neuen zu erstellen.",
    ),
    failed_page: (
        "Das Gerät konnte nicht eingerichtet werden",
        "Stube konnte das gerade nicht abschließen. Gehen Sie zurück zu Stube und erstellen Sie gleich einen neuen Link.",
    ),
    ..DE_DEVICE_SETUP
};
