//! What the consent sections say, in each language of the sign-in pages.

use super::ToolAccess;

#[derive(Debug)]
pub(super) struct Texts {
    pub(super) access: fn(ToolAccess) -> &'static str,
    pub(super) outside: &'static str,
    pub(super) always: &'static str,
    /// `when` is the module's English clause, for a module without one in this language.
    pub(super) sometimes: fn(when: &str) -> String,
    /// `when` is the module's clause in the language of these texts.
    pub(super) sometimes_translated: fn(when: &str) -> String,
    pub(super) core_tools: &'static str,
    pub(super) area_tools: fn(name: &str) -> String,
    pub(super) changes: &'static str,
    pub(super) asks_before_deleting: &'static str,
    /// `other` after deletions were named; `except` when a tool above always asks at times.
    pub(super) changes_unasked: fn(other: bool, except: bool) -> String,
    pub(super) revoking_asks: &'static str,
    pub(super) sharing_asks: &'static str,
    pub(super) outside_asks: fn(whatever_chosen: bool) -> String,
    pub(super) unattended: &'static str,
}

/// The texts for the BCP 47 tag `language`; English for one without texts.
pub(super) fn of(language: &str) -> &'static Texts {
    match language {
        "de-x-formal" => &DE_FORMAL,
        "de" => &DE,
        _ => &EN,
    }
}

const EN: Texts = Texts {
    access: |access| match access {
        ToolAccess::See => "can see",
        ToolAccess::Change => "can see and change",
        ToolAccess::Delete => "can see, change and delete",
    },
    outside: ", and send data outside your household",
    always: ". Stube always asks for confirmation.",
    sometimes: |when| format!(". Stube always asks {when}."),
    sometimes_translated: |when| format!(". Stube always asks {when}."),
    core_tools: "Account and household tools",
    area_tools: |name| format!("{name} tools"),
    changes: "Changes",
    asks_before_deleting: "It asks you before it uses a tool that can delete or overwrite. If \
                           the app cannot ask, Stube refuses.",
    changes_unasked: |other, except| {
        let what = if other { "other" } else { "these" };
        let except = if except {
            ", except where a tool above says that Stube always asks"
        } else {
            ""
        };
        format!("It can make {what} changes without asking you each time{except}.")
    },
    revoking_asks: "Revoking a share link always asks for confirmation.",
    sharing_asks: "Sharing a file, folder, calendar, address book or task list, and changing or \
                   ending a share, always asks for confirmation.",
    outside_asks: |whatever| {
        let choice = if whatever {
            ", whatever you choose here"
        } else {
            ""
        };
        format!("Tools that send data outside your household always ask{choice}.")
    },
    unattended: super::UNATTENDED_LABEL,
};

const DE: Texts = Texts {
    access: |access| match access {
        ToolAccess::See => "darf ansehen",
        ToolAccess::Change => "darf ansehen und ändern",
        ToolAccess::Delete => "darf ansehen, ändern und löschen",
    },
    outside: "; außerdem darf es Daten aus deinem Haushalt hinaus senden",
    always: ". Stube fragt immer nach.",
    sometimes: |when| format!(". Stube fragt in bestimmten Fällen immer nach: {when}."),
    sometimes_translated: |when| format!(". Stube fragt immer nach, {when}."),
    core_tools: "Werkzeuge für Konto und Haushalt",
    area_tools: |name| format!("Werkzeuge: {name}"),
    changes: "Änderungen",
    asks_before_deleting: "Du wirst gefragt, bevor die App ein Werkzeug nutzt, das löschen oder \
                           überschreiben kann. Kann die App nicht fragen, lehnt Stube ab.",
    changes_unasked: |other, except| {
        let what = if other { "andere" } else { "diese" };
        let except = if except {
            ", außer wo oben bei einem Werkzeug steht, dass Stube immer nachfragt"
        } else {
            ""
        };
        format!("Die App kann {what} Änderungen vornehmen, ohne dich jedes Mal zu fragen{except}.")
    },
    revoking_asks: "Bevor ein Freigabelink widerrufen wird, fragt Stube immer nach.",
    sharing_asks: "Beim Teilen einer Datei, eines Ordners, Kalenders, Adressbuchs oder einer \
                   Aufgabenliste und beim Ändern oder Beenden einer Freigabe fragt Stube immer \
                   nach.",
    outside_asks: |whatever| {
        let choice = if whatever {
            ", egal was du hier wählst"
        } else {
            ""
        };
        format!(
            "Werkzeuge, die Daten aus deinem Haushalt hinaus senden, fragen immer nach{choice}."
        )
    },
    unattended: "Löschen oder Überschreiben ohne Nachfrage erlauben",
};

const DE_FORMAL: Texts = Texts {
    outside: "; außerdem darf es Daten aus Ihrem Haushalt hinaus senden",
    asks_before_deleting: "Sie werden gefragt, bevor die App ein Werkzeug nutzt, das löschen oder \
                           überschreiben kann. Kann die App nicht fragen, lehnt Stube ab.",
    changes_unasked: |other, except| {
        let what = if other { "andere" } else { "diese" };
        let except = if except {
            ", außer wo oben bei einem Werkzeug steht, dass Stube immer nachfragt"
        } else {
            ""
        };
        format!("Die App kann {what} Änderungen vornehmen, ohne Sie jedes Mal zu fragen{except}.")
    },
    outside_asks: |whatever| {
        let choice = if whatever {
            ", egal was Sie hier wählen"
        } else {
            ""
        };
        format!("Werkzeuge, die Daten aus Ihrem Haushalt hinaus senden, fragen immer nach{choice}.")
    },
    ..DE
};
