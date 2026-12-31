//! German with "Sie": only the texts that differ from the ones with "du".

use super::account::{DE_FORMAL_LINKING, DE_FORMAL_SECURITY, DE_FORMAL_SETUP};
use super::apps::{DE_FORMAL_CONSENT, DE_FORMAL_DEVICE_SETUP};
use super::de::{DE, role};
use super::{Common, Device, HouseholdRefusal, Invite, Passkey, Proceed, Recovery, SignIn, Texts};

pub(super) const DE_FORMAL: Texts = Texts {
    common: Common {
        not_found: (
            "Diese Seite gibt es nicht.",
            "Prüfen Sie die Adresse oder gehen Sie zurück zu Stube.",
        ),
        unavailable: (
            "Anmelden geht gerade nicht",
            "Stube konnte das gerade nicht abschließen. Versuchen Sie es gleich noch einmal.",
        ),
        too_many_attempts: (
            "Zu viele Versuche",
            "Warten Sie ein paar Minuten und versuchen Sie es dann noch einmal.",
        ),
        unreadable_form: "Dieses Formular war nicht lesbar. Laden Sie die Seite neu und versuchen Sie es noch einmal.",
        expired_form: "Dieses Formular ist abgelaufen. Laden Sie die Seite neu und versuchen Sie es noch einmal.",
        ..DE.common
    },
    household_refusal: HouseholdRefusal {
        detail: "Die App braucht ein Konto in einem aktiven Haushalt, den sie nutzen kann. Bitten Sie jemanden aus Ihrem Haushalt um eine Einladung.",
        ..DE.household_refusal
    },
    sign_in: SignIn {
        intro: "Geben Sie Ihren Benutzernamen ein, um weiterzumachen.",
        intro_passkey: "Verwenden Sie Ihren Passkey oder machen Sie mit Ihrem Benutzernamen weiter.",
        failed: "Mit diesen Angaben hat das Anmelden nicht geklappt. Prüfen Sie sie und versuchen Sie es noch einmal.",
        password_intro: "Geben Sie Ihr Passwort und den Code aus Ihrer Authenticator-App ein.",
        recovery_intro: "Mit einem Wiederherstellungscode melden Sie sich einmal an. Dann können Sie einen neuen Passkey oder ein neues Passwort hinzufügen.",
        no_code: "Kein Code? Wer diesen Server betreibt, kann Ihnen einen Link zur Wiederherstellung erstellen.",
        link_intro: "Mit diesem Link kommen Sie wieder in Ihr Konto.",
        link_effect: "Machen Sie weiter, um einen Passkey oder ein Passwort mit einer Authenticator-App hinzuzufügen. Das Konto wird dabei in allen Browsern und Stube-Apps abgemeldet. Apps mit einem App-Passwort oder Zugriffstoken bleiben verbunden. Dieser Link gilt einmal.",
        provider_not_opened: "Öffnen Sie diese Adresse im Browser, um sich anzumelden.",
        provider_failed: "Das Anmelden hat nicht geklappt. Versuchen Sie es noch einmal oder melden Sie sich anders an.",
        provider_not_fresh: "Stube muss wissen, dass Sie es noch sind, aber der Anbieter hat Sie nicht neu anmelden lassen. Verwenden Sie dafür Ihren Passkey oder Ihr Passwort.",
        provider_unreachable: "Der Anbieter ist gerade nicht erreichbar. Melden Sie sich anders an.",
        ..DE.sign_in
    },
    invite: Invite {
        intro: |household, as_role| {
            format!(
                "Sie sind in den Haushalt {household} eingeladen. Ihre Rolle: {}.",
                role(as_role)
            )
        },
        have_account: "Haben Sie schon ein Konto?",
        step_name: "Wählen Sie einen Benutzernamen und geben Sie Ihren Namen ein.",
        step_passkey: "Erstellen Sie einen Passkey oder legen Sie ein Passwort mit einer Authenticator-App fest.",
        step_password: "Legen Sie ein Passwort mit einer Authenticator-App fest.",
        step_codes: "Sichern Sie Ihre Wiederherstellungscodes und öffnen Sie Stube.",
        once_passkey: "Ihr Konto entsteht erst, wenn Sie einen Passkey erstellt oder ein Passwort mit einer Authenticator-App festgelegt haben.",
        once_password: "Ihr Konto entsteht erst, wenn Sie ein Passwort mit einer Authenticator-App festgelegt haben.",
        your_name: "Ihr Name",
        add_key: "Öffnen Sie Ihre Authenticator-App und scannen Sie den QR-Code oder geben Sie den Schlüssel von Hand ein. Geben Sie dann die 6-stellige Zahl ein, die die App zeigt.",
        joined: (
            "Sie sind dem Haushalt beigetreten",
            "Im Kontomenü können Sie zwischen Haushalten wechseln.",
        ),
        invalid: (
            "Diese Einladung ist nicht gültig",
            "Sie ist abgelaufen, wurde zurückgezogen oder schon benutzt. Bitten Sie um einen neuen Link.",
        ),
        already_member: (
            "Sie sind schon Mitglied",
            "Ihr Konto gehört bereits zu diesem Haushalt.",
        ),
        username_taken: "Dieser Benutzername ist vergeben. Wählen Sie einen anderen.",
        username_invalid: "Nehmen Sie für den Benutzernamen 1 bis 64 Zeichen: a-z, 0-9, Punkt, Unterstrich und Bindestrich.",
        name_invalid: "Geben Sie Ihren Namen ein (höchstens 200 Zeichen).",
        page_outdated: "Diese Seite war veraltet und wurde neu geladen. Es wurde nichts gespeichert. Fügen \
                        Sie einen Passkey hinzu oder ein Passwort mit dem Code aus Ihrer Authenticator-App.",
        no_method: "Fügen Sie einen Passkey hinzu oder ein Passwort mit dem Code aus Ihrer Authenticator-App.",
        key_expired: "Dieses Formular ist abgelaufen. Richten Sie Ihre Authenticator-App mit dem neuen Schlüssel ein.",
        code_wrong: "Dieser Code stimmt nicht. Geben Sie die Zahl ein, die Ihre Authenticator-App jetzt zeigt.",
        passkey_in_use: "Dieser Passkey wird schon benutzt. Versuchen Sie es mit einem neuen.",
        sign_in_again: "Ihr Konto ist eingerichtet. Melden Sie sich mit Ihrem Passkey an.",
        qr_name: "QR-Code für Ihre Authenticator-App",
        key_copy_failed: "Kopieren ging nicht. Markieren Sie den Schlüssel.",
        ..DE.invite
    },
    recovery: Recovery {
        offer_intro: "Mit einem Wiederherstellungscode melden Sie sich an, wenn Sie Ihren Passkey oder Ihre Authenticator-App verlieren. Bewahren Sie die Codes nicht auf diesem Gerät auf.",
        heading: "Sichern Sie diese Wiederherstellungscodes",
        intro: "Bewahren Sie sie an einem sicheren Ort auf. Jeder Code gilt einmal. Sie sehen sie nur jetzt.",
        intro_replaced: "Bewahren Sie sie an einem sicheren Ort auf. Jeder Code gilt einmal. Sie sehen sie nur jetzt. Ihre alten Codes gelten nicht mehr.",
        copy_failed: "Die Codes konnten nicht kopiert werden. Markieren und kopieren Sie sie selbst.",
        ..DE.recovery
    },
    passkey: Passkey {
        try_again: "Dieser Passkey konnte nicht hinzugefügt werden. Versuchen Sie es noch einmal.",
        ..DE.passkey
    },
    proceed: Proceed {
        in_chosen_household: "in dem Haushalt, den Sie unten wählen,",
        ..DE.proceed
    },
    device: Device {
        intro: "Ihr Fernseher zeigt einen Code aus 8 Buchstaben.",
        code: "Code auf Ihrem Fernseher",
        is_this_the_code: "Ist das der Code auf Ihrem Fernseher?",
        in_front_of_you: "Erlauben Sie nur ein Gerät, das vor Ihnen steht. Stube kann nicht prüfen, welches Gerät fragt.",
        wrong_code: "Mit diesem Code wartet kein Gerät. Sehen Sie auf Ihrem Fernseher nach oder holen Sie sich dort einen neuen.",
        photos: "Ihre Fotos und Videos ansehen",
        music: "Ihre Musik hören",
        names: "Ihren Namen und den Namen Ihres Haushalts sehen",
        allowed: (
            "Ihr Fernseher meldet sich jetzt an.",
            "Sie können diese Seite schließen.",
        ),
        refused: (
            "Es wurde nichts erlaubt.",
            "Sie können diese Seite schließen.",
        ),
        gone: (
            "Dieser Code gilt nicht mehr.",
            "Holen Sie sich auf Ihrem Fernseher einen neuen.",
        ),
        no_household: (
            "Sie sind in keinem Haushalt.",
            "Ein Gerät meldet sich in einem Haushalt an. Lassen Sie sich von jemandem aus Ihrem einladen.",
        ),
        ..DE.device
    },
    security: DE_FORMAL_SECURITY,
    setup: DE_FORMAL_SETUP,
    linking: DE_FORMAL_LINKING,
    consent: DE_FORMAL_CONSENT,
    device_setup: DE_FORMAL_DEVICE_SETUP,
    tag: "de-x-formal",
    ..DE
};
