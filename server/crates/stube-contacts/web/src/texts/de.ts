import type { Texts } from "./index.ts";

type What = Parameters<Texts["audience"]["you"]>[0];
const these: Record<What, string> = {
  contact: "diesen Kontakt",
  contacts: "diese Kontakte",
};

const contacts = (count: number, shown = String(count)) =>
  `${shown} ${count === 1 ? "Kontakt" : "Kontakte"}`;
const are = (count: number) => (count === 1 ? "ist" : "sind");
const were = (count: number) => (count === 1 ? "wurde" : "wurden");

const everyone = "Alle im Haushalt außer Gästen";
const refreshed =
  "Kopien auf ihren Handys verschwinden, wenn diese das nächste Mal abgleichen.";
const signIn = "Lade die Seite neu und melde dich wieder an.";
/** The contacts that only this person sees. */
const alone = (locks: boolean) =>
  locks ? "Kontakte mit einem Schloss" : "Kontakte mit dem Hinweis „Privat“";
/** What to say without a sign-in, and when nobody knows whether something was done. */
const lost = (what: string, asked: string, once: string) => ({
  out: `Du bist abgemeldet. Deshalb lässt sich hier nichts ${what}. ${signIn}`,
  unknown: `Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob ${asked}. Versuche es noch einmal: ${once}.`,
});

/** Contacts in German with "du"; `de-formal.ts` has the texts that differ with "Sie". */
export const de: Texts = {
  contacts: "Kontakte",
  count: contacts,
  cancel: "Abbrechen",
  close: "Schließen",
  delete: "Löschen",
  done: "Fertig",
  save: "Speichern",
  tryAgain: "Noch einmal versuchen",
  addressBook: "Adressbuch",
  addressBooks: "Adressbücher",
  names: { private: "Privat", shared: "Haushalt" },
  page: {
    newContact: "Neuer Kontakt",
    more: "Weitere Aktionen",
    connect: "Handy verbinden",
    connectElsewhere:
      "Öffne die Einstellungen im Web und wähle „App-Passwörter und Token“.",
    import: "Kontakte importieren",
    newBook: "Neues Adressbuch",
    deletedBooks: "Gelöschte Adressbücher",
    saveAsFile: (name) => `${name} als Datei speichern`,
    refresh: "Neu laden",
    find: "Nach Name, Nummer, E-Mail oder Firma suchen",
    someBooks: (shown, all) =>
      `${String(shown)} von ${String(all)} Adressbüchern`,
    allBooks: (all) => `Alle ${String(all)} Adressbücher`,
    loading: "Kontakte werden geladen",
    loadFailed: "Die Kontakte konnten nicht geladen werden",
    found: (count, more) => `${String(count)}${more ? "+" : ""} gefunden`,
    noBook: "Kein Adressbuch ausgewählt",
    noMatch: "Keine passenden Kontakte",
    nobody: (query) =>
      `Bei niemandem hier steht „${query}“ in Name, Nummern, E-Mail-Adressen oder Firma.`,
    none: "Noch keine Kontakte",
    start:
      "Füge jemanden hinzu, importiere eine Datei aus deiner anderen Kontakte-App oder verbinde ein Handy.",
    choose: "Wähle einen Kontakt",
  },
  seen: {
    mixed: (locks) =>
      `${alone(locks)} siehst nur du. Die übrigen sehen auch andere.`,
    others: "Diese Kontakte sehen auch andere.",
    household: `${everyone} sehen diese Kontakte.`,
    you: "Diese Kontakte siehst in Stube nur du.",
    some: (locks) =>
      `${alone(locks)} siehst nur du. ${everyone} sehen die übrigen.`,
    someShort: (locks) => `${alone(locks)} siehst nur du.`,
  },
  menu: {
    of: (name) => `Aktionen für ${name}`,
    open: "Öffnen",
    edit: "Bearbeiten",
    move: "In ein anderes Adressbuch verschieben",
    moveTo: (name) => `Nach ${name} verschieben`,
    show: "Einblenden",
    hide: "Ausblenden",
    share: "Adressbuch teilen",
    rename: "Umbenennen",
    leave: "Adressbuch verlassen",
    takeOver: "Adressbuch übernehmen",
  },
  did: {
    saved: "Kontakt gespeichert",
    deleted: "Kontakt gelöscht",
    restored: "Kontakt wiederhergestellt",
    moved: (to) => `Kontakt nach ${to} verschoben`,
    bookAdded: (name) => `${name} hinzugefügt`,
    bookRenamed: (name) => `${name} umbenannt`,
    bookRestored: (name) => `${name} wiederhergestellt`,
    bookDeleted: (name) => `${name} gelöscht`,
    bookLeft: (name) => `${name} verlassen`,
    bookTaken: (name) => `${name} gehört jetzt dir`,
  },
  notices: {
    denied: "Das darfst du nicht mehr. Deshalb wurde nichts geändert.",
    gone: "Diesen Kontakt gibt es im Adressbuch nicht mehr.",
    goneOnMove: "Diesen Kontakt oder sein neues Adressbuch gibt es nicht mehr.",
    bookGone: "Dieses Adressbuch gibt es nicht mehr.",
    changed: (moving, here) =>
      `Jemand anderes hat diesen Kontakt inzwischen geändert. Deshalb wurde er nicht ${moving ? "verschoben" : "gelöscht"}. ${here ? "Das hier ist die neuere Fassung." : "Sieh ihn dir an, bevor du es noch einmal versuchst."}`,
  },
  books: {
    label: "Adressbücher, die zu sehen sind",
    you: "Nur du",
    household: everyone,
    people: (who) => who.replace(/^du/, "Du"),
    from: (owner, change) =>
      `${owner ? `Von ${owner}` : "Mit dir geteilt"}${change ? "" : ", nur zum Ansehen"}`,
    left: (change) =>
      `Gehört niemandem mehr${change ? "" : ", nur zum Ansehen"}`,
    more: (name) => `Mehr zu ${name}`,
  },
  audience: {
    unknown: "du und andere Personen",
    people: (names, others) => {
      const rest = `${String(others)} weitere ${others === 1 ? "Person" : "Personen"}`;
      const all = ["du", ...names, ...(others ? [rest] : [])];
      return `${all.slice(0, -1).join(", ")} und ${all.at(-1) ?? ""}`;
    },
    you: (what) =>
      `${what === "contact" ? "Diesen Kontakt siehst" : "Diese Kontakte siehst"} in Stube nur du. Wer den Server betreibt, kommt an die gespeicherten Daten.`,
    chosen: (who, what) =>
      `${what === "contact" ? "Diesen Kontakt" : "Diese Kontakte"} sehen: ${who}.`,
    household: (what, change) =>
      `${everyone} können ${these[what]} sehen${change ? " und ändern" : ""}.`,
    onlyLook: " Ändern kannst du hier nichts.",
    more: (owner) =>
      owner
        ? ` ${owner} kann dieses Adressbuch mit weiteren Personen teilen.`
        : " Wem das Adressbuch gehört, kann es mit weiteren Personen teilen.",
    left: (take) =>
      ` Dieses Adressbuch gehört niemandem mehr.${take ? " Du kannst es übernehmen." : ""}`,
  },
  labels: {
    mobile: "Mobil",
    home: "Zuhause",
    work: "Arbeit",
    main: "Hauptnummer",
    "home fax": "Fax zuhause",
    "work fax": "Fax bei der Arbeit",
    fax: "Fax",
    pager: "Pager",
    other: "Sonstiges",
  },
  label: {
    label: "Bezeichnung",
    ownWords: "Eigene Worte",
    none: "Keine Bezeichnung",
    own: "Eigene Bezeichnung",
  },
  contact: {
    unnamed: "Kontakt",
    back: "Zurück zu den Kontakten",
    loading: "Kontakt wird geladen",
    loadFailed: "Der Kontakt konnte nicht geladen werden",
    phone: "Telefon",
    phones: "Telefonnummern",
    email: "E-Mail",
    emails: "E-Mail-Adressen",
    address: "Adresse",
    addresses: "Adressen",
    about: "Über diesen Kontakt",
    more: "Weiteres",
    empty: "Zu diesem Kontakt ist noch nichts weiter gespeichert.",
    otherApp: "Von einer anderen App gespeichert",
    kinds: {
      nickname: "Spitzname",
      website: "Webseite",
      "instant message": "Chat",
      "social profile": "Soziales Netzwerk",
      anniversary: "Jahrestag",
      date: "Datum",
      "related person": "Nahestehende Person",
      role: "Funktion",
      department: "Abteilung",
      birthday: "Geburtstag",
      company: "Firma",
      "job title": "Position",
      notes: "Notizen",
      name: "Name",
      "name parts": "Teile des Namens",
    },
  },
  fields: {
    first_name: "Vorname",
    last_name: "Nachname",
    prefix: "Titel vor dem Namen",
    middle_name: "Weitere Vornamen",
    suffix: "Zusatz nach dem Namen",
    name: "Angezeigter Name",
    company: "Firma",
    job_title: "Position",
    notes: "Notizen",
  },
  address: {
    street: "Straße und Hausnummer",
    extended: "Wohnung oder Gebäude",
    po_box: "Postfach",
    postal_code: "Postleitzahl",
    city: "Ort",
    region: "Bundesland oder Region",
    country: "Land",
  },
  form: {
    new: "Neuer Kontakt",
    nameSection: "Name",
    moreNames: "Weitere Namensfelder",
    nameEmpty: "Leer: aus dem Namen oder der Firma gebildet",
    photo: "Foto",
    photoFile: "Fotodatei",
    choosePhoto: "Foto auswählen",
    changePhoto: "Foto ändern",
    removePhoto: "Foto entfernen",
    photoUnreadable:
      "Diese Datei lässt sich nicht als Bild anzeigen. Wähle eine andere aus.",
    keptAsIs: "Von einer anderen App gespeichert. Stube lässt es, wie es ist.",
    phones: {
      title: "Telefon",
      value: "Nummer",
      row: (at) => `Nummer ${String(at)}`,
      remove: (at) => `Nummer ${String(at)} entfernen`,
      add: "Nummer hinzufügen",
    },
    emails: {
      title: "E-Mail",
      value: "E-Mail-Adresse",
      row: (at) => `E-Mail ${String(at)}`,
      remove: (at) => `E-Mail ${String(at)} entfernen`,
      add: "E-Mail hinzufügen",
    },
    addresses: {
      title: "Adresse",
      row: (at) => `Adresse ${String(at)}`,
      remove: (at) => `Adresse ${String(at)} entfernen`,
      add: "Adresse hinzufügen",
    },
    birthday: "Geburtstag",
    day: "Tag",
    month: "Monat",
    year: "Jahr",
    noMonth: "Keiner",
    optional: "Optional",
    noName:
      "Gib einen Namen, eine Firma, eine Nummer oder eine E-Mail-Adresse ein.",
    noDay:
      "Wähle einen Tag und einen Monat, die es gibt. Das Jahr kann leer bleiben oder hat vier Ziffern.",
    entered: "Das hattest du eingegeben:",
    removed: "(entfernt)",
    newPicture: "Ein neues Bild",
    gone: "Diesen Kontakt gibt es im Adressbuch nicht mehr. Deshalb wurde nichts gespeichert.",
    newer:
      "Jemand anderes hat diesen Kontakt inzwischen geändert. Deshalb wurde nichts gespeichert. Das hier ist die neuere Fassung.",
    idle: "Noch ist nichts geändert. Gib es noch einmal ein und speichere, oder wähle „Abbrechen“, um die neuere Fassung zu behalten.",
    out: "Du bist abgemeldet. Deshalb lässt sich hier nichts speichern. Was du eingegeben hast, bleibt auf dieser Seite. Kopiere, was du brauchst. Lade dann die Seite neu und melde dich wieder an.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh in der Liste nach dem Kontakt, bevor du noch einmal speicherst.",
    full: (book) =>
      `In ${book} ist kein Platz mehr. Lösche dort einen Kontakt, bevor du einen neuen hinzufügst.`,
    tooLarge:
      "Dieser Kontakt ist zu groß. Kürze die Notizen oder entferne das Foto.",
    nothingSaved: "Es wurde nichts gespeichert.",
    changeUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht steht die Änderung schon im Adressbuch. Versuche es noch einmal: Geändert wird nur einmal.",
    addUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht steht der Kontakt schon im Adressbuch. Versuche es noch einmal: Hinzugefügt wird er nur einmal.",
    failed:
      "Das konnte nicht gespeichert werden. Prüfe deine Verbindung und versuche es noch einmal.",
    discardTitle: "Eingaben verwerfen?",
    discardAbout: "Sie sind nicht gespeichert.",
    keepEditing: "Weiter bearbeiten",
    discard: "Verwerfen",
  },
  deleteContact: {
    title: (name) => `„${name}“ löschen?`,
    you: "Der Kontakt wird in Stube und auf deinen Handys gelöscht. Nur du siehst ihn. Der Kontakt lässt sich 30 Tage lang zurückholen.",
    people:
      "Der Kontakt wird für alle, die dieses Adressbuch sehen, und auf ihren Handys gelöscht. Der Kontakt lässt sich 30 Tage lang zurückholen.",
    household:
      "Der Kontakt wird für alle im Haushalt und auf ihren Handys gelöscht. Der Kontakt lässt sich 30 Tage lang zurückholen.",
    action: "Kontakt löschen",
    lost: lost("löschen", "gelöscht wurde", "Gelöscht wird nur einmal"),
  },
  move: {
    where: (name) => `„${name}“ verschieben`,
    continue: "Weiter",
    title: (name, to) => `„${name}“ nach ${to} verschieben?`,
    action: (to) => `Nach ${to} verschieben`,
    stillYou: "Dort siehst ihn nur du, wie jetzt.",
    onlyYou: `Die anderen sehen diesen Kontakt dann nicht mehr. ${refreshed}`,
    shared: `${everyone} sehen diesen Kontakt dann und können ihn ändern.`,
    people: (who) => `Dort sehen diesen Kontakt: ${who}.`,
    household: `${everyone} sehen diesen Kontakt dann.`,
    lose: ` Wer nur das alte Adressbuch sieht, sieht ihn dann nicht mehr. ${refreshed}`,
    conflict: (to) =>
      `In ${to} gibt es diesen Kontakt schon, oder ein früherer Versuch läuft noch. Sieh dort nach, bevor du es noch einmal versuchst.`,
    full: (to) =>
      `In ${to} ist kein Platz mehr. Lösche dort einen Kontakt, bevor du diesen verschiebst.`,
    lost: lost(
      "verschieben",
      "der Kontakt verschoben wurde",
      "Verschoben wird nur einmal",
    ),
  },
  deleteBook: {
    title: (name) => `„${name}“ löschen?`,
    description: (count, shared) =>
      [
        count
          ? `Das Adressbuch mit ${count.replace(/e$/, "en")} wird gelöscht, auch auf deinen Handys.`
          : "Das Adressbuch wird gelöscht. Darin sind keine Kontakte.",
        ...(shared ? ["Die anderen sehen es dann nicht mehr."] : []),
        "Du kannst es 30 Tage lang unter „Weitere Aktionen“, „Gelöschte Adressbücher“ wiederherstellen.",
        ...(shared ? ["Nach dem Wiederherstellen siehst nur du es."] : []),
      ].join(" "),
    action: "Adressbuch löschen",
    lost: lost("löschen", "gelöscht wurde", "Gelöscht wird nur einmal"),
  },
  leave: {
    title: (name) => `„${name}“ verlassen?`,
    household: (name, change) =>
      `Damit endet nur die Freigabe mit deinem Namen. „${name}“ siehst du weiter, weil das Adressbuch mit dem ganzen Haushalt geteilt ist${change ? ". Vielleicht kannst du es dann nicht mehr ändern" : ""}.`,
    people: (name, owner) =>
      `Du siehst „${name}“ und seine Kontakte nicht mehr, auch nicht auf deinen Handys. ${owner ? `Nur ${owner}` : "Nur wem es gehört,"} kann es wieder mit dir teilen.`,
    lost: lost(
      "ändern",
      "du das Adressbuch verlassen hast",
      "Mehr als einmal geht nicht",
    ),
    ownerless: (name) =>
      `Du siehst „${name}“ und seine Kontakte nicht mehr, auch nicht auf deinen Handys. Es gehört niemandem mehr, der es wieder mit dir teilen könnte.`,
  },
  takeOver: {
    title: (name) => `„${name}“ übernehmen?`,
    description: (change) =>
      `Dieses Adressbuch gehört niemandem mehr. Danach gehört es dir, und du kannst ${change ? "" : "seine Kontakte ändern und "}es teilen, umbenennen und löschen. Für alle anderen bleibt alles gleich.`,
    hasOwner: "Dieses Adressbuch gehört inzwischen jemandem.",
    full: "Du hast schon 20 Adressbücher. Mehr sind für eine Person nicht möglich. Ein gelöschtes zählt mit, bis es endgültig weg ist.",
    lost: lost(
      "ändern",
      "das Adressbuch dir gehört",
      "Mehr als einmal geht nicht",
    ),
  },
  naming: {
    new: "Neues Adressbuch",
    rename: (name) => `„${name}“ umbenennen`,
    aboutNew:
      "Nur du siehst dieses Adressbuch und seine Kontakte, bis du es teilst. Es erscheint auch auf deinen verbundenen Handys.",
    aboutRename: (shared) =>
      `Seine Kontakte bleiben, wie sie sind.${shared ? " Alle, die es sehen, bekommen den neuen Namen." : ""}`,
    name: "Name",
    add: "Adressbuch hinzufügen",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh in deinen Adressbüchern nach, bevor du noch einmal speicherst.",
    lostNew: lost(
      "speichern",
      "gespeichert wurde",
      "Hinzugefügt wird nur einmal",
    ),
    lostRename: lost(
      "speichern",
      "gespeichert wurde",
      "Geändert wird nur einmal",
    ),
  },
  deleted: {
    title: "Gelöschte Adressbücher",
    description:
      "Ein Adressbuch kannst du 30 Tage lang mit allen seinen Kontakten wiederherstellen. Nach dem Wiederherstellen siehst nur du es.",
    until: (day) => `, bis ${day}`,
    none: "Du hast keine gelöschten Adressbücher.",
    loadFailed: "Die gelöschten Adressbücher konnten nicht geladen werden.",
    tooLate: (name) => `„${name}“ lässt sich nicht mehr wiederherstellen.`,
    signedOut: `Du bist abgemeldet. ${signIn}`,
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob das Adressbuch wiederhergestellt wurde. Versuche es noch einmal: Das passiert nur einmal.",
  },
  /** Was aus einem Adressbuch gelöscht oder dort ersetzt wurde. */
  recent: {
    title: "Zuletzt gelöscht",
    in: (book) => `Zuletzt gelöscht in ${book}`,
    description: (book) =>
      `In ${book} gelöschte oder ersetzte Kontakte lassen sich 30 Tage lang wiederherstellen.`,
    deleted: (day, until) => `Gelöscht am ${day}. Bis ${until}.`,
    replaced: (day, time, until) =>
      `Fassung vor der Änderung am ${day}, ${time}. Bis ${until}.`,
    none: "In den letzten 30 Tagen wurde aus diesem Adressbuch nichts gelöscht oder ersetzt.",
    loadFailed: "Die gelöschten Kontakte konnten nicht geladen werden.",
    question: (name) => `Frühere Fassung von „${name}“ wiederherstellen?`,
    replaces:
      "Falls es den Kontakt noch gibt, wird seine aktuelle Fassung ersetzt. Die aktuelle Fassung bleibt unter „Zuletzt gelöscht“ erhalten.",
    confirm: "Frühere Fassung wiederherstellen",
    tooLate: (name) => `„${name}“ lässt sich nicht mehr wiederherstellen.`,
    full: (book) =>
      `In ${book} ist kein Platz mehr. Lösche dort einen Kontakt, bevor du einen wiederherstellst.`,
    unreadable: (name) =>
      `„${name}“ lässt sich nicht lesen und deshalb nicht wiederherstellen.`,
    signedOut: `Du bist abgemeldet. ${signIn}`,
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob der Kontakt wiederhergestellt wurde. Versuche es noch einmal: Wiederhergestellt wird nur einmal.",
  },
  share: {
    about:
      "„Ansehen“ heißt, die Kontakte zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Nur du kannst das Adressbuch teilen, umbenennen oder löschen.",
    words: { kind: "Adressbuch", one: "Kontakt", many: "Kontakte" },
  },
  file: {
    saved: (name) => `${name} gespeichert`,
    named: (name) => `Kontakte ${name}`,
    failed: (name, why) => `${name} konnte nicht gespeichert werden. ${why}`,
    signedOut: `Du bist abgemeldet. ${signIn}`,
    denied: "Du kannst dieses Adressbuch nicht mehr öffnen.",
    app: "Versuche es noch einmal, aktualisiere die App oder speichere es im Web in Kontakte.",
    connection: "Prüfe deine Verbindung und versuche es noch einmal.",
  },
  import: {
    title: "Kontakte importieren",
    finished: "Import fertig",
    about:
      "Wähle eine Kontaktdatei (.vcf) aus, die du in deiner anderen Kontakte-App gespeichert hast. Bevor etwas hinzugefügt wird, siehst du, was passiert.",
    file: "Kontaktdatei",
    choose: "Datei auswählen",
    chooseOther: "Andere Datei auswählen",
    checking: "Datei wird geprüft",
    willAdd: (count, book) =>
      `${contacts(count)} ${count === 1 ? "kommt" : "kommen"} zu ${book} hinzu.`,
    nothingNew: "In dieser Datei ist kein neuer Kontakt.",
    nothingFits: "Aus dieser Datei lässt sich kein Kontakt hinzufügen.",
    alreadyThere: (count) => `${String(count)} ${are(count)} schon da.`,
    cannotAdd: (count) =>
      `${String(count)} ${count === 1 ? "lässt" : "lassen"} sich nicht hinzufügen.`,
    different: (count) =>
      `${contacts(count)} ${are(count)} schon da, in der Datei aber anders`,
    keep: "So lassen wie in Stube",
    keepAbout: "Für sie ändert sich nichts.",
    replace: "Durch die Datei ersetzen",
    replaceAbout: "Angaben, die nur in Stube stehen, gehen verloren.",
    differentList: "Kontakte, die in der Datei anders sind",
    willLeaveOut: (count) =>
      `${contacts(count)} ${count === 1 ? "wird" : "werden"} ausgelassen`,
    leftOut: (count) => `${contacts(count)} ${were(count)} ausgelassen`,
    filled: (count) =>
      `${contacts(count)} hatte${count === 1 ? "" : "n"} einen unvollständigen Namen. Stube hat ihn ergänzt`,
    converted: (count) =>
      `${contacts(count)} in einer anderen Version des Dateiformats ${count === 1 ? "wird" : "werden"} umgewandelt. Alle Angaben bleiben erhalten.`,
    unnamed: "Ohne Namen",
    line: (why, line) => `${why} · Zeile ${String(line)}`,
    andMore: (count) => `Und ${String(count)} weitere.`,
    add: (count) => `${contacts(count)} hinzufügen`,
    replaceSome: (count) => `${contacts(count)} ersetzen`,
    addAndReplace: (added, replaced) =>
      `${String(added)} hinzufügen und ${String(replaced)} ersetzen`,
    result: {
      all: (count, book) =>
        `${contacts(count)} aus dieser Datei ${are(count)} jetzt in ${book}.`,
      added: (count) => `${String(count)} hinzugefügt`,
      replaced: (count) => `${String(count)} ersetzt`,
      unchanged: (count) =>
        `${String(count)} ${count === 1 ? "war" : "waren"} schon da`,
      kept: (count) =>
        `${String(count)} wie in Stube gelassen, obwohl die Datei davon abweicht`,
      show: "Kontakte anzeigen",
    },
    signedOut: `Du bist abgemeldet. Deshalb lässt sich hier nichts importieren. ${signIn}`,
    checkFailed:
      "Die Datei konnte nicht geprüft werden. Es wurde nichts hinzugefügt. Prüfe deine Verbindung und versuche es noch einmal.",
    unreadable:
      "Diese Datei konnte nicht gelesen werden. Wähle sie noch einmal aus.",
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob die Kontakte hinzugefügt wurden. Versuche es noch einmal: Kontakte, die schon da sind, kommen nicht doppelt dazu.",
    failed:
      "Der Import hat nicht geklappt. Es wurde nichts hinzugefügt. Versuche es noch einmal.",
    refusals: (book) => ({
      400: "Das ist keine Kontaktdatei, oder sie ist nicht vollständig angekommen. Wähle eine Datei aus, die auf .vcf endet.",
      404: "Dieses Adressbuch gibt es nicht mehr.",
      413: "Diese Datei ist zu groß. Stube liest höchstens 64 MiB und 10.000 Kontakte auf einmal. Speichere deine Kontakte in kleineren Teilen und importiere sie einzeln.",
      429: "Auf dem Server laufen gerade andere Importe. Warte einen Moment und versuche es noch einmal.",
      507: `In ${book} passen 10.000 Kontakte. Diese Datei hat mehr, als noch hineinpassen. Es wurde nichts hinzugefügt.`,
    }),
    reasons: {
      too_large: "Größer als 1 MiB",
      too_many_lines: "Länger als 5.000 Zeilen",
      unfinished: "Ein Teil davon fehlt",
      nested: "Darin steckt ein anderer Kontakt",
      version: "Das Format ist unbekannt",
      characters: "Die Buchstaben sind nicht sicher lesbar",
      no_name: "Auch Firma, E-Mail und Nummer fehlen",
      unreadable: "Eine Zeile davon ist nicht lesbar",
      repeated: "Steht mehr als einmal in der Datei",
      from_name: "Aus den anderen Teilen des Namens",
      from_company: "Aus der Firma",
      from_email: "Aus der E-Mail-Adresse",
      from_phone: "Aus der Telefonnummer",
      different: "Nicht wie in Stube",
    },
    otherReason: "Nicht lesbar",
  },
};
