import { de as shared } from "../de.ts";
import type { AdminTexts } from "./index.ts";

/** The server's names of the search languages. */
const languages: Partial<Record<string, string>> = {
  danish: "Dänisch",
  dutch: "Niederländisch",
  english: "Englisch",
  finnish: "Finnisch",
  french: "Französisch",
  german: "Deutsch",
  hungarian: "Ungarisch",
  italian: "Italienisch",
  norwegian: "Norwegisch",
  portuguese: "Portugiesisch",
  romanian: "Rumänisch",
  russian: "Russisch",
  spanish: "Spanisch",
  swedish: "Schwedisch",
  turkish: "Türkisch",
};

/** Admin in German with "du"; `de-formal.ts` has the texts that differ with "Sie". */
export const de: AdminTexts = {
  language: "de",
  common: shared.common,
  roles: shared.roles,
  admin: {
    label: "Verwaltung",
    forbidden:
      "Nur die Haushaltsleitung und Admins des Haushalts können die Verwaltung öffnen",
    groups: {
      people: "Haushalt",
      safe: "Backups und Speicher",
      setup: "Einrichtung",
    },
    intros: {
      apps: "Wähle aus, welche Apps dieser Haushalt nutzt.",
      modules: "Apps, die andere gebaut haben, aus ihren Releases auf GitHub.",
      search:
        "Lege fest, wie die Suche Texte liest, oder baue ihren Index neu auf.",
      signIn: "Wie sich Personen anmelden und zum Haushalt dazukommen.",
      backups:
        "Backups dieses Servers, um nach einem Ausfall alles zurückzuholen.",
      storage:
        "Sieh, wie viel Platz jede Person belegt, und lege Grenzen fest.",
      data: "Alles als Kopie mitnehmen oder den Haushalt löschen.",
      members: "Wer zum Haushalt gehört und was jede Person darf.",
      invitations: "Lade jemanden mit einem Link in diesen Haushalt ein.",
    },
    sections: {
      backups: "Backups",
      members: "Mitglieder",
      invitations: "Einladungen",
      apps: "Apps",
      modules: "Module",
      storage: "Speicher",
      search: "Suche",
      signIn: "Anmeldung",
      data: "Daten des Haushalts",
    },
  },
  overview: {
    name: "Name des Haushalts",
    renamed: "Haushalt umbenannt.",
  },
  members: {
    roleOf: (person) => `Rolle von ${person}`,
    roleChanged: (person, role) => `${person} hat jetzt die Rolle ${role}.`,
    thisHousehold: "diesen Haushalt",
    signOut: "Abmelden",
    signOutOne: (person) => `${person} abmelden`,
    signOutQuestion: (person) => `${person} abmelden?`,
    signOutEffect: (household, person) =>
      `Browser, Apps und verbundene Geräte, etwa für die Sicherung vom Handy, haben keinen Zugriff mehr auf ${household}, bis sich ${person} wieder anmeldet. Andere Haushalte sind nicht betroffen.`,
    revokeToo: (household) =>
      `Auch App-Passwörter und Zugriffstoken für ${household} widerrufen`,
    revokeTooAdvice: "Sonst funktionieren sie weiter.",
    signedOut: (person) => `${person} wurde abgemeldet.`,
    remove: "Entfernen",
    removeOne: (person) => `${person} entfernen`,
    removeQuestion: (person) => `${person} entfernen?`,
    removeEffect:
      "Diese Person hat sofort keinen Zugriff mehr auf den Haushalt. Tritt sie nicht wieder bei, werden nach 30 Tagen ihr privater Kalender, ihre privaten Kontakte, ihre private Aufgabenliste und alle weiteren, die nur sie sehen kann, gelöscht. Was sie davon teilt, bleibt für alle, die es sehen können.",
    removed: (person) => `${person} wurde entfernt.`,
  },
  invitations: {
    link: "Einladungslink",
    once: "Der Link ist nur jetzt zu sehen. Schicke ihn der Person, die du einlädst.",
    copy: "Link kopieren",
    copied: "Link kopiert.",
    copyFailed:
      "Der Link konnte nicht kopiert werden. Markiere ihn und kopiere ihn.",
    role: "Rolle",
    validFor: "Gültig für",
    days: (count) => (count === 1 ? "1 Tag" : `${String(count)} Tage`),
    create: "Link erstellen",
    pending: "Offen",
    none: "Keine offenen Einladungen.",
    list: "Offene Einladungen",
    state: (expires, uses, most) =>
      `Läuft ab: ${expires} · ${String(uses)} von ${String(most)} verwendet`,
    revoke: "Widerrufen",
    revokeOne: (role, expires) =>
      `Einladung widerrufen: ${role}, läuft ab: ${expires}`,
    revoked: "Einladung widerrufen.",
  },
  joinRules: {
    title: "Beitrittsregeln",
    intro:
      "Wer sich über einen vertrauenswürdigen Anbieter anmeldet und zu einer Regel passt, wird gefragt, ob er oder sie beitreten möchte. Ohne Regeln kommt man nur mit einer Einladung in den Haushalt.",
    none: "Noch keine Regeln: In den Haushalt kommt man nur mit einer Einladung.",
    noProvider:
      "Noch darf kein Anbieter Personen in Haushalte bringen. Wer diesen Server betreibt, kann das einem Anbieter erlauben.",
    provider: "Anbieter",
    match: "Vergleichen",
    emailDomain: "E-Mail-Domain",
    claim: "Claim",
    value: "Wert",
    joinsAs: "Rolle nach dem Beitritt",
    emailAt: (domain) => `Bestätigte E-Mail-Adresse bei ${domain}`,
    claimIs: (claim, value) => `Claim ${claim ?? "(ohne Namen)"} ist ${value}`,
    from: (provider, role) => `${provider} · Rolle: ${role}`,
    active: "Aktiv",
    waiting: "Wartet auf Freigabe",
    add: "Regel hinzufügen",
    added:
      "Regel hinzugefügt. Sie gilt erst, wenn die Person sie freigibt, die diesen Server betreibt.",
    remove: "Entfernen",
    removeOne: (rule) => `Regel entfernen: ${rule}`,
    removed: "Regel entfernt.",
  },
  recoveries: {
    title: "Links zur Wiederherstellung",
    intro:
      "Wer diesen Server betreibt, kann einen Link zur Wiederherstellung erstellen. Damit richtet jemand eine neue Anmeldung ein. Hier steht jeder Link, der für ein Mitglied erstellt wurde.",
    none: "Für kein Mitglied dieses Haushalts wurde ein Link zur Wiederherstellung erstellt.",
    issued: (by, person) =>
      by === null
        ? `Für ${person} wurde ein Link zur Wiederherstellung erstellt`
        : `${by} hat einen Link zur Wiederherstellung für ${person} erstellt`,
    deletedAccount: "Ein gelöschtes Konto",
    used: (when) => `Verwendet: ${when}`,
    unused: "Nicht verwendet",
  },
  recoveryLinks: {
    title: "Jemanden wieder hereinlassen",
    intro:
      "Wenn sich jemand nicht mehr anmelden kann, erstelle einen Link zur Wiederherstellung und gib ihn der Person vertraulich.",
    choose: "Person auswählen",
    people: "Personen",
    worksUntil: (when) => `Ein Link gilt bis ${when}`,
    runsServer:
      "Betreibt diesen Server. Erstelle den Link auf dem Server selbst.",
    make: "Link erstellen",
    makeOne: (person) => `Link erstellen: ${person}`,
    makeQuestion: (person) =>
      `Link zur Wiederherstellung für ${person} erstellen?`,
    makeEffect: (username) =>
      `Wer den Link öffnet, kann das Konto ${username} übernehmen, mit allem, was es in Stube sehen kann.`,
    effects: {
      once: "Der Link funktioniert einmal und gilt eine Stunde.",
      ends: (person) =>
        `Wird er verwendet, ist ${person} in allen Browsern und Stube-Apps abgemeldet und kann danach eine neue Anmeldung einrichten.`,
      keeps:
        "Passkeys, Passwort, Wiederherstellungscodes, App-Passwörter, Zugriffstoken und verknüpfte Anmeldungen funktionieren weiter. Das gilt auch für jede App, die ein App-Passwort oder einen Zugriffstoken verwendet.",
      replaces: "Er ersetzt den Link, der jetzt noch gilt.",
    },
    made: (person) => `Link zur Wiederherstellung für ${person}`,
    madeAdvice: (until, person) =>
      `Funktioniert einmal und gilt bis ${until}. Wer ihn öffnet, kann das Konto übernehmen. Gib ihn deshalb nur an ${person}.`,
    link: "Link zur Wiederherstellung",
    linkAdvice:
      "Der Link ist nur jetzt zu sehen. Stube kann ihn nicht noch einmal zeigen.",
    copy: "Link kopieren",
    copied: "Link kopiert.",
    copyFailed:
      "Der Link konnte nicht kopiert werden. Markiere ihn und kopiere ihn.",
    revoke: "Link widerrufen",
    revokeOne: (person) => `Link widerrufen: ${person}`,
    revoked: (person) =>
      `Der Link zur Wiederherstellung für ${person} gilt nicht mehr.`,
  },
  apps: {
    changed: (app, on) =>
      `${app} ist ${on ? "eingeschaltet" : "ausgeschaltet"}. Die Mitglieder sehen das, wenn sie Stube das nächste Mal laden.`,
    reads: (apps) => `Darf lesen: ${apps}`,
    deleteData: "Daten löschen",
    deleteDataOf: (app) => `Daten löschen: ${app}`,
    deleteQuestion: (app) => `Alle Daten von ${app} löschen?`,
    deleteEffect:
      "Alles, was der Haushalt in dieser App gespeichert hat, wird endgültig gelöscht. Sichere vorher, was du behalten möchtest.",
    deleting: (app) => `Die Daten von ${app} werden gelöscht.`,
    typeToConfirm: (app) => `Gib zur Bestätigung ${app} ein`,
  },
  data: {
    export: "Export",
    exportAdvice:
      "Ein ZIP-Archiv mit den Kalendern, Kontakten, Aufgaben und Abläufen, die dem Haushalt gehören. Es ist ohne Stube lesbar. Du kannst es 7 Tage lang herunterladen.",
    exportMissing:
      "Der Export enthält keine Dateien, Notizen, Fotos, Musik oder Tabellen und nichts, was Mitglieder privat aufbewahren.",
    exportInstead:
      "Jedes Mitglied muss die eigenen Dateien selbst sichern: Öffne Dateien, gehe zu „Eigene Dateien“ und wähle Details und dann „Als ZIP herunterladen“. In diesem ZIP sind auch Notizen, Fotos und Musik. Mache dasselbe für jeden geteilten Bereich. Öffne jede Tabelle und exportiere sie.",
    exportAll: "Haushalt exportieren",
    delete: "Haushalt löschen",
    deleteEffect:
      "Löscht den Haushalt und alles darin, für alle Mitglieder. Sichere vorher, was du behalten möchtest.",
    deleteQuestion: (household) => `${household} löschen?`,
    deleteFinal:
      "Alle haben sofort keinen Zugriff mehr. Nach 30 Tagen werden alle Daten des Haushalts endgültig gelöscht. Bis dahin kann ihn zurückholen, wer den Server betreibt. Backups und Kopien auf Geräten werden nicht gelöscht.",
    typeToConfirm: (household) => `Gib zur Bestätigung ${household} ein`,
    deleted: (household) => `Der Haushalt ${household} wurde gelöscht.`,
    accessEnds:
      "Die Mitglieder haben jetzt keinen Zugriff mehr. 30 Tage lang kann den Haushalt zurückholen, wer den Server betreibt.",
    toSignIn: "Zur Anmeldung",
  },
  storage: {
    quotas: "Speicherlimits",
    account: "Konto",
    used: "Belegt",
    reserved: "Reserviert",
    quota: "Limit",
    noLimit: "Kein Limit",
    manage: "Verwalten",
    total: (accounts) =>
      accounts === 1
        ? "Summe für 1 geladenes Konto"
        : `Summe für ${String(accounts)} geladene Konten`,
    storageOf: (person) => `Speicher von ${person}`,
    change: "Limit ändern",
    changeOf: (person) => `Limit ändern: ${person}`,
    quotaOf: (person) => `Limit von ${person}`,
    quotaAdvice:
      "Liegt das Limit unter dem belegten Speicher, werden nur neue Uploads abgelehnt.",
    inGigabytes: "Limit in GB",
    invalid: (example) =>
      `Gib eine Zahl in Gigabyte ein, etwa 50 oder ${example}.`,
    removeLimit: "Limit aufheben",
    changed: (person, size) => `Das Limit von ${person} ist jetzt ${size}.`,
    limitRemoved: (person) => `${person} hat jetzt kein Speicherlimit mehr.`,
  },
  search: {
    language: "Sprache der Suche",
    automatic: "Automatisch (Deutsch, Englisch)",
    nameOf: (language) => languages[language] ?? language,
    languageAdvice:
      "„Automatisch“ findet deutsche und englische Wortformen und Umlaute in jeder Schreibweise. Eine einzelne Sprache findet nur ihre eigenen Wortformen. Wenn du sie änderst, wird der Suchindex neu aufgebaut.",
    changed: (language) =>
      `Sprache der Suche: ${language}. Der Suchindex wird gerade neu aufgebaut.`,
    rebuild: "Suchindex neu aufbauen",
    rebuilding: "Der Suchindex wird neu aufgebaut …",
    rebuilt: "Der Suchindex wurde neu aufgebaut.",
    rebuildingFor: "Der Suchindex wird für die neue Sprache neu aufgebaut.",
    failed:
      "Der Suchindex konnte nicht neu aufgebaut werden. Versuche es später noch einmal.",
    photos: {
      label: "Fotos nach dem finden, was sie zeigen",
      about:
        "Dein Server liest, was auf den Fotos ist. So findet eine Suche nach „Hund“ Fotos von Hunden. Fotos und Suchtexte bleiben auf diesem Server.",
      noWorker:
        "Fotos lassen sich noch nicht nach dem finden, was sie zeigen, denn auf diesem Server ist der Foto-Dienst nicht eingerichtet.",
      workerGone:
        "Der Foto-Dienst antwortet seit einiger Zeit nicht. So lange lassen sich Fotos nicht nach dem finden, was sie zeigen.",
      guide: "Foto-Dienst einrichten",
      offQuestion: "Fotos nicht mehr nach dem finden, was sie zeigen?",
      offDetail:
        "Stube löscht, was es in den Fotos dieses Haushalts gelesen hat. Die Fotos bleiben, und Namen, Orte und Daten finden sie weiterhin. Wenn du es wieder einschaltest, liest Stube alle Fotos neu. Das kann Stunden dauern.",
      off: "Ausschalten",
    },
    faces: {
      label: "Personen auf Fotos erkennen",
      about:
        "Stube findet die Gesichter auf den Fotos des Haushalts. Mitglieder können dann in Fotos unter „Personen“ Namen vergeben und die Fotos einer Person öffnen.",
      noWorker:
        "Personen lassen sich auf Fotos noch nicht finden, denn auf diesem Server ist der Foto-Dienst nicht eingerichtet.",
      workerGone:
        "Der Foto-Dienst antwortet seit einiger Zeit nicht. So lange werden auf Fotos keine neuen Personen gefunden.",
      onQuestion: "Personen auf Fotos erkennen?",
      onDetail:
        "Stube sucht in allen Fotos dieses Haushalts nach Gesichtern, auch in denen anderer Mitglieder, und speichert, wie jedes Gesicht aussieht. Frage vorher die Menschen auf deinen Fotos. Alles bleibt auf diesem Server. Mitglieder sehen nur Personen auf Fotos, die sie sehen dürfen, und Gäste sehen niemanden. Du kannst es jederzeit ausschalten und alles davon löschen.",
      on: "Einschalten",
      kept: "Die bisher gefundenen Gesichter und Namen sind noch gespeichert.",
      delete: "Alle Gesichtsdaten löschen",
      deleteQuestion: "Alle Gesichtsdaten löschen?",
      deleteDetail:
        "Stube löscht alle Gesichter, Personen und Namen dieses Haushalts. Das lässt sich nicht rückgängig machen. Deine Fotos bleiben, wie sie sind.",
      deleting: "Alle Gesichtsdaten werden gelöscht …",
      deleted: "Alle Gesichtsdaten wurden gelöscht.",
    },
  },
  providers: {
    title: "Anbieter für die Anmeldung",
    intro:
      "Mit dem Konto eines anderen Dienstes kann man sich an diesem Stube anmelden, sobald man es verknüpft hat.",
    manage: "Anbieter verwalten",
    none: "Noch keine Anbieter.",
    signInWith: (provider) => `Mit ${provider} anmelden`,
    edit: "Bearbeiten",
    editOne: (provider) => `${provider} bearbeiten`,
    add: "Anbieter hinzufügen",
    addTitle: "Anbieter für die Anmeldung hinzufügen",
    added: (provider) =>
      `${provider} wurde hinzugefügt. Verknüpfe dein eigenes Konto unter „Kontosicherheit“.`,
    saved: "Anbieter gespeichert.",
    name: "Name",
    nameAdvice: "Steht auf der Anmeldeseite, zum Beispiel Kanidm.",
    shortName: "Kurzname",
    shortNameAdvice:
      "Teil der Weiterleitungs-URL. Er lässt sich später nicht ändern.",
    redirect: "Trage diese Weiterleitungs-URL beim Anbieter ein:",
    copyRedirect: "Weiterleitungs-URL kopieren",
    redirectCopied: "Weiterleitungs-URL kopiert.",
    redirectCopyFailed:
      "Kopieren ging nicht. Markiere stattdessen die Weiterleitungs-URL.",
    issuer: "Issuer-URL",
    issuerAdvice: "Die Adresse des Anbieters für OpenID Connect.",
    clientId: "Client-ID",
    clientSecret: "Client-Secret",
    keepSecret: "Lass das Feld leer, um das bisherige zu behalten.",
    secretAdvice: "Stube speichert es verschlüsselt und zeigt es nie wieder.",
    remove: "Anbieter entfernen",
    removeQuestion: (provider) => `${provider} entfernen?`,
    removeEffect:
      "Niemand kann sich mehr damit anmelden. Beitrittsregeln, die diesen Anbieter verwenden, werden auch entfernt.",
    removed: (provider) => `${provider} wurde entfernt.`,
  },
  modules: {
    show: "Module anzeigen",
    none: "Hier wurde noch kein Modul installiert.",
    list: "Versionen von Modulen",
    restart:
      "Starte Stube neu, um die Änderung abzuschließen. Bis dahin bleibt alles, wie es war.",
    states: {
      fetching: "Wird von GitHub geholt…",
      checking: "Wird geprüft…",
      ready: "Bereit zur Durchsicht. Es läuft noch nicht.",
      failed: "Diese Version lässt sich nicht installieren.",
      running: "Läuft",
      notRunning: "Freigegeben, läuft aber nicht",
      stops: "Läuft bis zum nächsten Neustart",
      kept: "Läuft nicht. Bleibt hier, damit du zu dieser Version zurückkehren kannst.",
    },
    notRunning: {
      "restart-needed": "Startet beim nächsten Neustart",
      "installing-off":
        "Läuft nicht, weil die Einstellungsdatei des Servers installierte Module abschaltet.",
      disabled:
        "Läuft nicht, weil die Einstellungsdatei des Servers es abschaltet.",
      damaged:
        "Läuft nicht, weil die gespeicherten Dateien beschädigt sind. Füge dieselbe Version noch einmal hinzu oder gib eine andere frei.",
      "replaced-by-folder":
        "Läuft nicht, weil im Modulordner des Servers ein Modul mit derselben ID liegt.",
      "folder-unreadable":
        "Läuft nicht, weil Stube den Modulordner des Servers nicht lesen konnte. Prüfe den Ordner und starte dann neu.",
      "cannot-run":
        "Läuft nicht, weil es nicht zu dieser Version von Stube passt. Suche nach einer neueren Version.",
    },
    failures: {
      "github-unreachable":
        "GitHub hat nicht geantwortet. Prüfe die Internetverbindung des Servers, verwirf diesen Eintrag und versuche es noch einmal.",
      "github-busy":
        "GitHub möchte gerade weniger Anfragen. Verwirf diesen Eintrag und versuche es in einer Stunde noch einmal.",
      "repository-not-found":
        "Auf GitHub gibt es kein öffentliches Repository mit diesem Namen.",
      "release-not-found": "Das Repository hat kein Release dieser Version.",
      "release-changeable":
        "Der Autor könnte dieses Release noch ändern. Bitte ihn, im Repository unveränderliche Releases einzuschalten und die Version noch einmal zu veröffentlichen.",
      "file-missing":
        "Im Release fehlt eine der beiden Dateien module.toml und module.wasm.",
      "file-too-large": "Eine Datei dieses Releases ist zu groß.",
      "digest-mismatch": "Eine Datei ist nicht die, die GitHub beschreibt.",
      "version-mismatch": "Das Modul selbst nennt eine andere Version.",
      "id-invalid": "Die ID des Moduls ist ungültig.",
      "other-publisher":
        "Ein Modul mit dieser ID kommt hier schon aus einem anderen Repository.",
      "id-taken": "Ein anderes Modul auf diesem Server hat diese ID.",
      "check-interrupted":
        "Stube wurde beendet, während es diese Version prüfte. Verwirf diesen Eintrag, bevor du es noch einmal versuchst.",
      "installing-off":
        "Die Einstellungsdatei des Servers schaltet das Installieren ab.",
      "cannot-run": "Diese Version kann hier nicht laufen. Für den Autor:",
    },
    nowReady: (module) => `${module} ist bereit zur Durchsicht.`,
    nowFailed: (module) => `${module} lässt sich nicht installieren.`,
    add: "Modul hinzufügen…",
    addTitle: "Modul hinzufügen",
    addAdvice:
      "Stube holt die Version und prüft sie. Sie läuft erst, wenn du sie freigibst.",
    repository: "Repository auf GitHub",
    repositoryAdvice: "Die Adresse oder besitzer/name.",
    version: "Version",
    versionAdvice: "Die genaue Nummer, etwa 1.2.0.",
    fetch: "Holen",
    review: "Ansehen",
    reviewOne: (module) => `${module} ansehen`,
    discard: "Verwerfen",
    discardOne: (module) => `${module} verwerfen`,
    question: (module, version) => `Darf ${module} ${version} laufen?`,
    trust:
      "Installiere ein Modul nur, wenn du seinem Autor vertraust. Stube begrenzt, was es erreicht. Alle Einträge unter seiner ID kann es aber verwenden.",
    from: "Repository",
    fingerprint: "SHA-256 der Dateien",
    usedBefore: (module) =>
      `Auf diesem Server wurde schon einmal ein Modul mit dieser ID genutzt. ${module} kann dessen Einträge verwenden. Mit der Freigabe wird das Modul in jedem Haushalt ausgeschaltet, in dem es an war, bis es dort wieder jemand einschaltet.`,
    lost: (running, approved) =>
      `Version ${running} läuft noch, und ${approved} ist noch nicht gestartet. Wenn du diese Version jetzt freigibst, kannst du nur noch zu ${approved} zurückkehren. Um erst zu sehen, ob ${approved} funktioniert, brich ab und starte Stube neu.`,
    lostAfterStop: (running, stopped) =>
      `Version ${running} läuft noch, wird mit dieser Freigabe aber gelöscht. Zurückkehren kannst du dann nur noch zu ${stopped}, die beendet wurde. Um ${running} zu behalten, brich ab und kehre zuerst zu ihr zurück.`,
    can: "Was es kann",
    reads: "Liest Einträge.",
    changes: "Legt Einträge an und ändert sie.",
    deletes: "Kann Einträge löschen.",
    asks: "Ein Assistent fragt jedes Mal nach.",
    isNew: "Neu",
    doesMore: "Kann mehr als vorher",
    gone: "Nicht mehr dabei",
    approve: "Freigeben",
    approved: (module) => `${module} startet beim nächsten Neustart.`,
    keepsRunning: (module) => `${module} läuft weiter.`,
    goBackMenu: "Zurückkehren…",
    goBackTo: (module) => `Zu ${module} zurückkehren`,
    goBack: "Zu dieser Version zurückkehren",
    startAgainMenu: "Wieder starten…",
    startAgainOne: (module) => `${module} wieder starten`,
    startAgain: "Wieder starten",
    stop: "Beenden",
    stopOne: (module) => `${module} beenden`,
    stopQuestion: (module) => `${module} beenden?`,
    stopEffect:
      "Es endet beim nächsten Neustart. Die Einträge bleiben, aber niemand kann sie lesen oder exportieren, bis das Modul wieder läuft. Du kannst es hier ohne Download wieder starten.",
    willNotStart: (module) => `${module} wird nicht gestartet.`,
    stopped: (module) => `${module} endet beim nächsten Neustart.`,
  },
  serverFolders: {
    title: "Ordner auf den Festplatten des Servers",
    intro:
      "Wähle, welche Haushalte einen Ordner in Dateien zeigen dürfen. Haushaltsleitung und Admins binden ihn dann dort unter „Mounts“ ein. Stube ändert die Dateien darin nie.",
    show: "Ordner anzeigen",
    none: "In der Einstellungsdatei des Servers stehen noch keine Ordner. Die Anleitung „Mounted folders“ beschreibt, wie man einen hinzufügt.",
    list: "Ordner",
    missing:
      "Dieser Ordner war beim Start von Stube nicht da. Prüfe die Festplatte.",
    unreadable:
      "Stube konnte diesen Ordner beim Start nicht lesen. Prüfe die Festplatte.",
    overlaps:
      "Stube öffnet diesen Ordner nicht, weil er sich mit dem Ordner überschneidet, in dem Stube seine eigenen Daten speichert. Trage in der Einstellungsdatei einen anderen Ordner ein und starte Stube dann neu.",
    fixed: "In der Einstellungsdatei festgelegt",
    fixedHousehold: "In der Einstellungsdatei festgelegt.",
    choose: "Haushalte auswählen",
    chooseFor: (folder) => `Haushalte auswählen: ${folder}`,
    question: (folder) => `Wer darf ${folder} verwenden?`,
    effect:
      "Ein Haushalt, den du abwählst, kann den Ordner nicht mehr verwenden. Die Dateien auf der Festplatte bleiben.",
    households: "Haushalte",
    everyone: "Alle Haushalte",
    everyoneAdvice: "Auch solche, die später dazukommen.",
    nobody: "Noch kein Haushalt",
    changed: (folder, households) => `${folder}: ${households}.`,
    notChanged: (folder, reason) => `${folder} wurde nicht geändert: ${reason}`,
    noneYet: "Noch wird kein Ordner angeboten. Füge den ersten hinzu.",
    addedOverlaps:
      "Stube öffnet diesen Ordner nicht, weil er sich mit dem Ordner überschneidet, in dem Stube seine eigenen Daten speichert. Entferne ihn hier und füge einen anderen hinzu.",
    diskGone: (disk) =>
      `Niemand kann diesen Ordner jetzt verwenden. Seine Festplatte „${disk}“ steht nicht mehr in der Einstellungsdatei.`,
    restored:
      "Der Server wurde aus einem Backup wiederhergestellt. Prüfe, ob das noch der richtige Ordner ist. Bis dahin kann ihn niemand verwenden.",
    missingNow: "Dieser Ordner ist gerade nicht da. Prüfe die Festplatte.",
    unreadableNow:
      "Stube kann diesen Ordner gerade nicht lesen. Prüfe die Festplatte.",
    use: "Diesen Ordner verwenden",
    useFolder: (folder) => `Diesen Ordner verwenden: ${folder}`,
    more: (folder) => `Mehr zu ${folder}`,
    changedMeanwhile:
      "Jemand hat inzwischen etwas geändert. Du siehst jetzt den aktuellen Stand. Prüfe ihn und versuche es noch einmal.",
    goneMeanwhile: (folder) => `Jemand hat ${folder} inzwischen entfernt.`,
    name: "Name",
    addMenu: "Ordner hinzufügen…",
    added: (folder) => `${folder} wurde hinzugefügt.`,
    renameMenu: "Umbenennen…",
    renameTitle: (folder) => `${folder} umbenennen`,
    renameEffect:
      "Haushalte, die den Ordner schon eingebunden haben, behalten ihren Namen dafür.",
    rename: "Umbenennen",
    removeMenu: "Entfernen…",
    removeTitle: (folder) => `${folder} entfernen?`,
    removeEffect: "Die Dateien auf der Festplatte bleiben, wie sie sind.",
    unused: "Noch kein Haushalt kann diesen Ordner verwenden.",
    used: (households) =>
      `Diese Haushalte dürfen ihn jetzt verwenden: ${households}. Danach können sie ihn in Dateien nicht mehr verwenden.`,
    usedByAll:
      "Alle Haushalte dürfen ihn jetzt verwenden. Danach können sie ihn in Dateien nicht mehr verwenden.",
    addedAgain:
      "Wenn du denselben Ordner später wieder hinzufügst, gilt er als neu. Haushalte müssen ihn wieder einbinden. Frühere Freigaben und Links kommen nicht zurück.",
    remove: "Entfernen",
    removed: (folder) =>
      `${folder} wurde entfernt. Die Dateien auf der Festplatte bleiben.`,
    adding: {
      title: "Ordner hinzufügen",
      intro:
        "Wähle einen Ordner auf den Festplatten des Servers. Stube zeigt, was darin ist, und ändert es nie.",
      chooseDisk: "Festplatte auswählen",
      folder: "Ordner",
      up: "Nach oben",
      foldersIn: (place) => `Ordner in ${place}`,
      loading: "Wird geladen…",
      nothingHere: "Hier gibt es keinen Ordner zum Hinzufügen.",
      nothingInside: "Darin sind keine Ordner.",
      tooMany: "Es gibt mehr Ordner, als hier Platz haben.",
      nameAdvice:
        "Haushalte sehen diesen Namen, nicht den Ort auf der Festplatte.",
      add: "Ordner hinzufügen",
      addNamed: (folder) => `${folder} hinzufügen`,
    },
  },
  backups: {
    title: "Backups",
    none: "Noch kein Backup verzeichnet",
    noneAdvice:
      "Prüfe, ob geplante Backups eingeschaltet sind und ein getrennter Speicher angeschlossen ist.",
    lastGood: (when) => `Letztes gelungenes Backup: ${when}`,
    noSuccess: "Noch kein gelungenes Backup verzeichnet.",
    stopped:
      "Es werden keine Backups mehr gemacht. Prüfe den Zeitplan und schließe den bisherigen Speicher wieder an.",
    full: "Das Ziel für Backups ist voll. Schaffe dort Platz oder wähle ein anderes Ziel.",
    failed: "Der letzte Versuch ist fehlgeschlagen.",
    failedAdvice:
      "Sieh im Protokoll des Backup-Dienstes nach und schließe den bisherigen Speicher vor dem nächsten Versuch wieder an.",
    update: {
      copied: (when) =>
        `Letztes Update: ${when}. Vorher wurde eine Kopie der Datenbank gemacht.`,
      noDestination: (when) =>
        `Das letzte Update (${when}) lief ohne Kopie der Datenbank, weil kein Ziel für Backups eingerichtet ist.`,
      noStep: (when) =>
        `Das letzte Update (${when}) lief ohne den Schritt, der vorher eine Kopie der Datenbank macht. Die Anleitung zu Backups beschreibt, wie man ihn einrichtet.`,
      withoutCopy: (when, reason) =>
        `Achtung: Das letzte Update (${when}) lief ohne Kopie der Datenbank, weil sie nicht gemacht werden konnte: ${reason === null ? "kein Grund verzeichnet" : `„${reason}“`}.`,
    },
    checkAgain: "Noch einmal prüfen",
    recover: "So stellst du Stube wieder her",
    recoverSteps: [
      "Auch wenn ein Backup als gelungen verzeichnet ist, kann die Kopie inzwischen fehlen. Lass den alten Server ausgeschaltet. Wer den Server betreibt, prüft zuerst auf einem leeren Ersatzserver eine vertrauenswürdige Kopie vollständig und stellt sie dann mit dem getrennt aufbewahrten Schlüssel wieder her. Wenn einer der Schritte fehlschlägt, bleibt der Ersatzserver vom Netz.",
      "Spätere Änderungen gehen verloren. Schließe externe Medien getrennt wieder an. Prüfe Mitglieder, Freigaben und Anmeldungen. Widerrufe wiederhergestellte Sitzungen und App-Passwörter, die nicht mehr gelten sollen, bevor du den Zugang wieder öffnest.",
    ],
  },
};
