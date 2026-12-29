//! German, with "du". The word list is in the `stube-ui` skill.

use stube_sdk::Role;

use super::{Common, Invite, Passkey, Proceed, Recovery, Texts};

pub(super) const DE: Texts = Texts {
    lang: "de",
    common: Common {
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
    invite: Invite {
        join: |household| format!("{household} beitreten"),
        intro: |household, role| {
            let role = match role {
                Role::Owner => "Haushaltsleitung",
                Role::Admin => "Admin",
                Role::Member => "Mitglied",
                Role::Guest => "Gast",
            };
            format!("Du bist in den Haushalt {household} eingeladen. Deine Rolle: {role}.")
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
        username: "Benutzername",
        your_name: "Dein Name",
        with_passkey: "Passkey erstellen und beitreten",
        or_password: "Oder mit Passwort",
        add_key: "Füge diesen Schlüssel in deiner Authenticator-App hinzu. Gib dann den Code ein, den sie zeigt.",
        key: "Schlüssel",
        open_authenticator: "In der Authenticator-App öffnen",
        password: "Passwort (12 bis 128 Zeichen)",
        code: "Code aus der Authenticator-App",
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
