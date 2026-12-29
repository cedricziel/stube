//! English.

use stube_sdk::Role;

use super::{Common, Invite, Passkey, Proceed, Recovery, Texts};

pub(in crate::pages) const EN: Texts = Texts {
    lang: "en",
    common: Common {
        sign_in: "Sign in",
        open_stube: "Open Stube",
        unavailable: (
            "Sign-in is unavailable",
            "Stube could not finish this right now. Try again in a moment.",
        ),
        too_many_attempts: ("Too many attempts", "Wait a few minutes, then try again."),
        refused: "Request refused",
        foreign_form: "This form was not sent from this Stube.",
        unreadable_form: "This form could not be read. Reload the page and try again.",
        expired_form: "This form has expired. Reload the page and try again.",
    },
    invite: Invite {
        join: |household| format!("Join {household}"),
        intro: |household, role| {
            let role = match role {
                Role::Owner => "an owner",
                Role::Admin => "an admin",
                Role::Member => "a member",
                Role::Guest => "a guest",
            };
            format!("You are invited to join {household} as {role}.")
        },
        have_account: "Already have an account?",
        what_next: "What happens next",
        step_name: "Choose a username and enter your name.",
        step_passkey: "Create a passkey, or set a password with an authenticator app.",
        step_password: "Set a password with an authenticator app.",
        step_codes: "Save your recovery codes and open Stube.",
        create_account: "Create an account",
        once_passkey: "Your account is made only once you have created a passkey, or set a password with an authenticator app.",
        once_password: "Your account is made only once you have set a password with an authenticator app.",
        username: "Username",
        your_name: "Your name",
        with_passkey: "Create a passkey and join",
        or_password: "Or use a password",
        add_key: "Add this key to your authenticator app, then enter the code it shows.",
        key: "Key",
        open_authenticator: "Open in authenticator app",
        password: "Password (12 to 128 characters)",
        code: "Authenticator code",
        with_password: "Create account with a password",
        joined: (
            "You joined the household",
            "You can switch households from your account menu.",
        ),
        invalid: (
            "This invitation is not valid",
            "It may have expired, been revoked or been used. Ask for a new link.",
        ),
        already_member: (
            "You are already a member",
            "Your account already belongs to this household.",
        ),
        may_not_join: (
            "This account cannot join",
            "This account may not join households.",
        ),
        username_taken: "That username is taken. Choose another one.",
        username_invalid: "Use 1 to 64 characters from a-z, 0-9, dot, underscore and hyphen for the username.",
        name_invalid: "Enter your name (up to 200 characters).",
        page_outdated: "This page was out of date, so it has been reloaded. Nothing was saved. Add a \
                        passkey, or a password with the code from your authenticator.",
        no_method: "Add a passkey, or a password with the code from your authenticator.",
        key_expired: "This form has expired. Set up your authenticator with the new key.",
        password_short: "Use at least 12 characters for the password.",
        password_long: "Use at most 128 characters for the password.",
        code_wrong: "That code does not match. Enter the number your authenticator shows now.",
        passkey_in_use: "That passkey is already in use. Try again with a new one.",
        sign_in_again: "Your account is set up. Sign in with your passkey.",
    },
    recovery: Recovery {
        offer_title: "Save recovery codes",
        offer_intro: "A recovery code signs you in when you lose your passkey or authenticator. Keep them somewhere else than this device.",
        show: "Show recovery codes",
        later: "Later",
        title: "Recovery codes",
        heading: "Save these recovery codes",
        intro: "Keep these somewhere safe. Each code works once. They are shown only now.",
        intro_replaced: "Keep these somewhere safe. Each code works once. They are shown only now; your old codes no longer work.",
        copy: "Copy codes",
        copied: "Codes copied.",
        copy_failed: "The codes could not be copied. Select them and copy them.",
        download: "Download codes",
        saved: "I saved them",
    },
    passkey: Passkey {
        not_added: "No passkey was added.",
        refused: "That passkey could not be added.",
        try_again: "That passkey could not be added. Try again.",
        unavailable: "A passkey cannot be added right now.",
    },
    proceed: Proceed {
        title: "Continue",
        heading: |name| format!("Continue as {name}"),
        signs_in_as: "signs in as",
        in_household: "in",
        in_chosen_household: "in the household you choose below",
        sentence_end: ".",
        household: "Household",
        allow: "Continue",
        cancel: "Cancel",
        other_account: "Use another account",
    },
};
