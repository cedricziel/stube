//! German, with "du". The word list is in the `stube-ui` skill.

use stube_sdk::Role;

use super::{Common, Invite, Passkey, Proceed, Recovery, SignIn, Texts};

pub(super) fn role(role: Role) -> &'static str {
    match role {
        Role::Owner => "Haushaltsleitung",
        Role::Admin => "Admin",
        Role::Member => "Mitglied",
        Role::Guest => "Gast",
    }
}

pub(super) const DE: Texts = Texts {
    lang: "de",
    common: Common {
        proceed: "Weiter",
        username: "Benutzername",
        code: "Code aus der Authenticator-App",
        not_found: (
            "Diese Seite gibt es nicht.",
            "Prüfe die Adresse oder geh zurück zu Stube.",
        ),
        not_allowed: (
            "Nicht erlaubt",
            "Diese Seite lässt sich so nicht verwenden.",
        ),
        sign_in: "Anmelden",
        open_stube: "Stube öffnen",
        unavailable: (
            "Anmelden geht gerade nicht",
            "Stube konnte das gerade nicht abschließen. Versuche es gleich noch einmal.",
        ),
        too_many_attempts: (
            "Zu viele Versuche",
            "Warte ein paar Minuten und versuche es dann noch einmal.",
        ),
        refused: "Anfrage abgelehnt",
        foreign_form: "Dieses Formular kam nicht von diesem Stube.",
        unreadable_form: "Dieses Formular war nicht lesbar. Lade die Seite neu und versuche es noch einmal.",
        expired_form: "Dieses Formular ist abgelaufen. Lade die Seite neu und versuche es noch einmal.",
    },
    sign_in: SignIn {
        with_provider: |provider| format!("Mit {provider} anmelden"),
        intro: "Gib deinen Benutzernamen ein, um weiterzumachen.",
        intro_passkey: "Verwende deinen Passkey oder mach mit deinem Benutzernamen weiter.",
        with_passkey: "Mit Passkey anmelden",
        to_password: "Weiter mit Passwort",
        to_recovery: "Wiederherstellungscode verwenden",
        other_ways: "Andere Wege zum Anmelden",
        failed: "Mit diesen Angaben hat das Anmelden nicht geklappt. Prüfe sie und versuche es noch einmal.",
        password_title: "Mit Passwort anmelden",
        password_intro: "Gib dein Passwort und den Code aus deiner Authenticator-App ein.",
        password: "Passwort",
        recovery_intro: "Mit einem Wiederherstellungscode meldest du dich einmal an. Dann kannst du einen neuen Passkey oder ein neues Passwort hinzufügen.",
        recovery_code: "Wiederherstellungscode",
        no_code: "Kein Code? Wer diesen Server betreibt, kann dir einen Link zur Wiederherstellung erstellen.",
        link_title: "Neuen Weg zum Anmelden hinzufügen",
        link_intro: "Mit diesem Link kommst du wieder in dein Konto.",
        link_effect: "Mach weiter, um einen Passkey oder ein Passwort mit einer Authenticator-App hinzuzufügen. Das Konto wird dabei in allen Browsern und Stube-Apps abgemeldet. Apps mit einem App-Passwort oder Zugriffstoken bleiben verbunden. Dieser Link gilt einmal.",
        passkey_unavailable: "Mit einem Passkey anmelden geht gerade nicht.",
        passkey_off: "Unter dieser Serveradresse gibt es keine Passkeys.",
        passkey_not_used: "Es wurde kein Passkey verwendet.",
        passkey_failed: "Mit diesem Passkey hat das Anmelden nicht geklappt.",
        provider_not_opened: "Öffne diese Adresse im Browser, um dich anzumelden.",
        provider_failed: "Das Anmelden hat nicht geklappt. Versuche es noch einmal oder melde dich anders an.",
        provider_not_fresh: "Stube muss wissen, dass du es noch bist, aber der Anbieter hat dich nicht neu anmelden lassen. Verwende dafür deinen Passkey oder dein Passwort.",
        provider_unreachable: "Der Anbieter ist gerade nicht erreichbar. Melde dich anders an.",
        link_gone: (
            "Dieser Link funktioniert nicht",
            "Er wurde schon benutzt, ist älter als eine Stunde, wurde durch einen neueren ersetzt oder zurückgezogen.",
        ),
    },
    invite: Invite {
        join: |household| format!("{household} beitreten"),
        intro: |household, as_role| {
            format!(
                "Du bist in den Haushalt {household} eingeladen. Deine Rolle: {}.",
                role(as_role)
            )
        },
        have_account: "Hast du schon ein Konto?",
        what_next: "So geht es weiter",
        step_name: "Wähle einen Benutzernamen und gib deinen Namen ein.",
        step_passkey: "Erstelle einen Passkey oder lege ein Passwort mit einer Authenticator-App fest.",
        step_password: "Lege ein Passwort mit einer Authenticator-App fest.",
        step_codes: "Sichere deine Wiederherstellungscodes und öffne Stube.",
        create_account: "Konto erstellen",
        once_passkey: "Dein Konto entsteht erst, wenn du einen Passkey erstellt oder ein Passwort mit einer Authenticator-App festgelegt hast.",
        once_password: "Dein Konto entsteht erst, wenn du ein Passwort mit einer Authenticator-App festgelegt hast.",
        your_name: "Dein Name",
        with_passkey: "Passkey erstellen und beitreten",
        or_password: "Oder mit Passwort",
        add_key: "Öffne deine Authenticator-App und scanne den QR-Code oder gib den Schlüssel von Hand ein. Gib dann die 6-stellige Zahl ein, die die App zeigt.",
        key: "Schlüssel",
        open_authenticator: "In der Authenticator-App öffnen",
        qr_name: "QR-Code für deine Authenticator-App",
        copy_key: "Schlüssel kopieren",
        key_copied: "Schlüssel kopiert.",
        key_copy_failed: "Kopieren ging nicht. Markiere den Schlüssel.",
        password: "Passwort (12 bis 128 Zeichen)",
        with_password: "Konto mit Passwort erstellen",
        joined: (
            "Du bist dem Haushalt beigetreten",
            "Im Kontomenü kannst du zwischen Haushalten wechseln.",
        ),
        invalid: (
            "Diese Einladung ist nicht gültig",
            "Sie ist abgelaufen, wurde zurückgezogen oder schon benutzt. Bitte um einen neuen Link.",
        ),
        already_member: (
            "Du bist schon Mitglied",
            "Dein Konto gehört bereits zu diesem Haushalt.",
        ),
        may_not_join: (
            "Dieses Konto kann nicht beitreten",
            "Dieses Konto darf keinem Haushalt beitreten.",
        ),
        username_taken: "Dieser Benutzername ist vergeben. Wähle einen anderen.",
        username_invalid: "Nimm für den Benutzernamen 1 bis 64 Zeichen: a-z, 0-9, Punkt, Unterstrich und Bindestrich.",
        name_invalid: "Gib deinen Namen ein (höchstens 200 Zeichen).",
        page_outdated: "Diese Seite war veraltet und wurde neu geladen. Es wurde nichts gespeichert. Füge \
                        einen Passkey hinzu oder ein Passwort mit dem Code aus deiner Authenticator-App.",
        no_method: "Füge einen Passkey hinzu oder ein Passwort mit dem Code aus deiner Authenticator-App.",
        key_expired: "Dieses Formular ist abgelaufen. Richte deine Authenticator-App mit dem neuen Schlüssel ein.",
        password_short: "Das Passwort braucht mindestens 12 Zeichen.",
        password_long: "Das Passwort darf höchstens 128 Zeichen haben.",
        code_wrong: "Dieser Code stimmt nicht. Gib die Zahl ein, die deine Authenticator-App jetzt zeigt.",
        passkey_in_use: "Dieser Passkey wird schon benutzt. Versuche es mit einem neuen.",
        sign_in_again: "Dein Konto ist eingerichtet. Melde dich mit deinem Passkey an.",
    },
    recovery: Recovery {
        offer_title: "Wiederherstellungscodes sichern",
        offer_intro: "Mit einem Wiederherstellungscode meldest du dich an, wenn du deinen Passkey oder deine Authenticator-App verlierst. Bewahre die Codes nicht auf diesem Gerät auf.",
        show: "Wiederherstellungscodes zeigen",
        later: "Später",
        title: "Wiederherstellungscodes",
        heading: "Sichere diese Wiederherstellungscodes",
        intro: "Bewahre sie an einem sicheren Ort auf. Jeder Code gilt einmal. Du siehst sie nur jetzt.",
        intro_replaced: "Bewahre sie an einem sicheren Ort auf. Jeder Code gilt einmal. Du siehst sie nur jetzt. Deine alten Codes gelten nicht mehr.",
        copy: "Codes kopieren",
        copied: "Codes kopiert.",
        copy_failed: "Die Codes konnten nicht kopiert werden. Markiere und kopiere sie selbst.",
        download: "Codes herunterladen",
        saved: "Ich habe sie gesichert",
    },
    passkey: Passkey {
        not_added: "Es wurde kein Passkey hinzugefügt.",
        refused: "Dieser Passkey konnte nicht hinzugefügt werden.",
        try_again: "Dieser Passkey konnte nicht hinzugefügt werden. Versuche es noch einmal.",
        unavailable: "Gerade kann kein Passkey hinzugefügt werden.",
    },
    proceed: Proceed {
        title: "Weiter",
        heading: |name| format!("Weiter als {name}"),
        signs_in_as: "meldet sich als",
        in_household: "im Haushalt",
        in_chosen_household: "in dem Haushalt, den du unten wählst,",
        sentence_end: " an.",
        household: "Haushalt",
        allow: "Weiter",
        cancel: "Abbrechen",
        other_account: "Anderes Konto verwenden",
    },
};
