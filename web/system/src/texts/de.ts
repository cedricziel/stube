import type { Texts } from "./index.ts";

/** Settings in German with "du"; `de-formal.ts` has the texts that differ with "Sie". */
export const de: Texts = {
  common: {
    cancel: "Abbrechen",
    close: "Schließen",
    create: "Erstellen",
    done: "Fertig",
    save: "Speichern",
    tryAgain: "Erneut versuchen",
  },
  problems: {
    answered: (status) => `Der Server hat mit ${String(status)} geantwortet`,
    unreachable: "Stube ist nicht erreichbar",
    unknown: "Etwas ist schiefgegangen",
    server: {
      known: {
        unauthenticated: {
          title: "Du bist nicht mehr angemeldet",
          detail: "Melde dich an und versuche es noch einmal.",
        },
        "step-up-required": {
          title: "Bestätige zuerst, dass du es bist",
          detail: "Melde dich noch einmal an und versuche es dann erneut.",
        },
        "precondition-failed": {
          title: "Das wurde inzwischen geändert",
          detail:
            "Jemand hat das inzwischen geändert. Sieh es dir an und versuche es noch einmal.",
        },
        "rate-limited": {
          title: "Zu oft versucht",
          detail: "Warte einen Moment und versuche es dann noch einmal.",
        },
        "not-ready": {
          title: "Stube startet noch",
          detail: "Versuche es in einer Minute noch einmal.",
        },
        internal: {
          title: "Auf dem Server ist etwas schiefgegangen",
          detail:
            "Auf dem Server ist etwas schiefgegangen. Versuche es später noch einmal.",
        },
        validation: { title: "Etwas stimmt hier noch nicht" },
      },
      failed: (words) => `Das ging nicht: „${words}“`,
      says: (words) => `Der Server meldet: „${words}“`,
    },
  },
  settings: {
    label: "Einstellungen",
    groups: { you: "Du", home: "Dieses Zuhause", stube: "Stube" },
    sections: {
      profile: "Profil",
      security: "Sicherheit",
      sessions: "Sitzungen und Geräte",
      access: "App-Passwörter und Token",
      households: "Haushalte",
      storage: "Speicher",
      appearance: "Darstellung",
      language: "Sprache",
      data: "Meine Daten",
    },
  },
  profile: {
    intro: "So sieht dich dein Haushalt.",
    displayName: "Anzeigename",
    username: "Benutzername",
    email: "E-Mail",
    verified: "Bestätigt.",
    unverified: "Nicht bestätigt. Ein Admin deines Haushalts kann sie ändern.",
    saved: "Profil gespeichert.",
  },
  sessions: {
    intro: "Hier bist du gerade angemeldet.",
    thisDevice: "Dieses Gerät",
    signedIn: (when) => `angemeldet am ${when}`,
    lastUsed: (when) => `zuletzt verwendet am ${when}`,
    signOut: "Abmelden",
    signOutOf: (client) => `${client} abmelden`,
    signOutQuestion: (client) => `${client} abmelden?`,
    signedOut: (client) => `${client} wurde abgemeldet.`,
    everywhereAdvice:
      "Melde deine anderen Geräte auf einmal ab. Du entscheidest, ob dieses angemeldet bleibt.",
    everywhere: "Überall abmelden",
    everywhereQuestion: "Überall abmelden?",
    everywhereEffect:
      "Browser, Apps, die Sicherung vom Handy und verbundene Assistenten müssen sich neu anmelden.",
    keepThis: "Dieses Gerät angemeldet lassen",
    revokeToo: "Auch App-Passwörter und Zugriffstoken widerrufen",
    revokeTooAdvice: "Sonst funktionieren sie weiter.",
    othersSignedOut: "Deine anderen Geräte wurden abgemeldet.",
    unsaved: (count) =>
      `Text in ${count === 1 ? "1 Notiz" : `${String(count)} Notizen`} ist nur auf diesem Gerät. Beim Abmelden wird er gelöscht. Um ihn zu behalten, brich ab und öffne zuerst Notizen.`,
    signOutAndDelete: "Abmelden und löschen",
  },
  security: {
    intro: "Damit zeigst du beim Anmelden, dass du es bist.",
  },
  passkeys: {
    title: "Passkeys",
    none: "Noch keine Passkeys.",
    addedAt: (when) => `hinzugefügt am ${when}`,
    maybeCopied:
      "Dieser Passkey wurde vielleicht kopiert. Entferne ihn, wenn du ihn nicht selbst kopiert hast.",
    name: "Name des Passkeys",
    nameAdvice: "Hilft dir, deine Passkeys zu unterscheiden, etwa „Handy“.",
    unnamed: "Passkey",
    add: "Passkey hinzufügen",
    added: "Passkey hinzugefügt.",
    notAdded: "Es wurde kein Passkey hinzugefügt.",
    exists: "Dieses Gerät hat schon einen Passkey für dein Konto.",
    unsupported: "Dieser Browser kann keine Passkeys erstellen.",
    remove: "Entfernen",
    removeOne: (name) => `Passkey ${name} entfernen`,
    removeQuestion: (name) => `Passkey ${name} entfernen?`,
    removeEffect: "Du kannst dich damit nicht mehr anmelden.",
    removed: (name) => `${name} wurde entfernt.`,
  },
  password: {
    title: "Passwort und Authenticator-App",
    intro:
      "Zu einem Passwort gehört immer ein Code aus einer Authenticator-App. Wenn du beides neu einrichtest, gilt das bisherige nicht mehr.",
    done: "Passwort und Authenticator-App sind eingerichtet.",
    change: "Passwort ändern",
    setUp: "Passwort einrichten",
    new: "Neues Passwort",
    repeat: "Passwort wiederholen",
    differ: "Die Passwörter stimmen nicht überein.",
    scan: "Öffne deine Authenticator-App und scanne den QR-Code, oder gib den Schlüssel von Hand ein. Trage dann die 6-stellige Zahl ein, die die App zeigt.",
    qrCode: "QR-Code für deine Authenticator-App",
    openApp: "In einer Authenticator-App öffnen",
    key: "Schlüssel zum Einrichten",
    copyKey: "Schlüssel kopieren",
    keyCopied: "Schlüssel kopiert.",
    keyCopyFailed: "Kopieren ging nicht. Markiere stattdessen den Schlüssel.",
    code: "Code aus der App",
    set: "Passwort festlegen",
    saved: "Passwort und Authenticator-App gespeichert.",
  },
  recoveryCodes: {
    title: "Wiederherstellungscodes",
    intro:
      "Mit einem Wiederherstellungscode meldest du dich an, wenn du weder Passkey noch Authenticator-App zur Hand hast.",
    none: "Du hast keine Wiederherstellungscodes. Ohne sie kommst du vielleicht nicht mehr in dein Konto, wenn du deinen Passkey oder deine Authenticator-App verlierst.",
    once: "Die Codes sind nur jetzt zu sehen. Bewahre sie sicher auf. Mit jedem kannst du dich einmal anmelden.",
    copy: "Codes kopieren",
    copied: "Codes kopiert.",
    copyFailed:
      "Die Codes konnten nicht kopiert werden. Markiere sie und kopiere sie.",
    create: "Wiederherstellungscodes erstellen",
    createNew: "Neue Wiederherstellungscodes erstellen",
    createQuestion: "Neue Wiederherstellungscodes erstellen?",
    createEffect:
      "Deine bisherigen Wiederherstellungscodes funktionieren dann nicht mehr.",
    createCodes: "Codes erstellen",
  },
  access: {
    intro: "Zugänge für Apps und Skripte, die in deinem Namen handeln.",
    all: "Alle App-Passwörter und Token",
    apps: "Apps",
    revoke: "Widerrufen",
    revokeOne: (name) => `${name} widerrufen`,
    neverUsed: "Nie verwendet",
    lastUsed: (when) => `zuletzt verwendet am ${when}`,
  },
  appPasswords: {
    title: "App-Passwörter",
    intro:
      "Apps, die sich nicht mit einem Passkey anmelden können, etwa für Musik oder Kalender, verwenden ein App-Passwort. Erstelle für jedes Gerät ein eigenes, damit du es einzeln widerrufen kannst.",
    none: "Noch keine App-Passwörter.",
    create: "App-Passwort erstellen",
    notNeeded: "Hier braucht keine App ein App-Passwort.",
    describe:
      "Gib dem Gerät einen Namen und wähle, welche Apps es verwenden darf.",
    once: "Das Passwort ist nur jetzt zu sehen. Gib es zusammen mit deinem Benutzernamen in der App ein.",
    createdAt: (when) => `erstellt am ${when}`,
    unconfirmed: (name, revoke) =>
      `Der Server hat das App-Passwort für ${name} nicht bestätigt. Vielleicht gibt es jetzt eines, das niemand verwendet. Wenn es in dieser Liste steht, wähle „${revoke}“ und erstelle ein neues.`,
    slow: "Es gibt noch keine Antwort. Du kannst warten oder abbrechen. Wenn du abbrichst, gibt es vielleicht ein App-Passwort, das niemand verwendet.",
    created: (name) => `App-Passwort für ${name}`,
    username: "Benutzername",
    password: "Passwort",
    server: (app) => `Server für ${app}`,
    deviceName: "Name des Geräts",
    copy: "Passwort kopieren",
    copied: "Passwort kopiert.",
    copyFailed:
      "Das Passwort konnte nicht kopiert werden. Markiere es und kopiere es.",
    revoked: (name) => `${name} kann sich nicht mehr anmelden.`,
  },
  tokens: {
    title: "Zugriffstoken",
    intro:
      "Skripte und Werkzeuge greifen mit einem Token in deinem Namen auf die API von Stube zu, und zwar in diesem Haushalt. Ein Token läuft ab. Widerrufe ihn, sobald du ihn nicht mehr brauchst.",
    none: "Noch keine Token.",
    create: "Token erstellen",
    describe: "Gib dem Token einen Namen und wähle, was er darf.",
    created: (name) => `Token ${name}`,
    once: "Der Token ist nur jetzt zu sehen. Speichere ihn dort, wo das Skript oder Werkzeug ihn liest.",
    readOnly: (app) => `${app} (nur lesen)`,
    readAndChange: (app) => `${app} (lesen und ändern)`,
    expires: (when) => `läuft ab am ${when}`,
    expiresAt: (when) => `Läuft ab am ${when}.`,
    name: "Name",
    allowChanges: "Änderungen erlauben",
    expiresAfter: "Läuft ab nach",
    days: (count) => `${String(count)} Tagen`,
    year: "1 Jahr",
    copy: "Token kopieren",
    copied: "Token kopiert.",
    copyFailed:
      "Der Token konnte nicht kopiert werden. Markiere ihn und kopiere ihn.",
    revoked: (name) => `${name} funktioniert nicht mehr.`,
  },
  phone: {
    title: (app) => `Handy mit „${app}“ verbinden`,
    list: "Verbundene Handys",
    none: "Noch kein Handy verbunden.",
    byHand: "Von Hand verbinden",
    byHandAdvice:
      "Erstelle ein App-Passwort für das Handy. Gib es dort dann mit diesen Werten ein.",
    describe: "Gib dem Handy einen Namen, damit du es einzeln trennen kannst.",
    once: "Das Passwort ist nur jetzt zu sehen. Gib es mit den anderen Werten auf dem Handy ein.",
    alsoOpens: (apps) => `Öffnet auch ${apps}`,
    lastUsed: (when) => `Zuletzt verwendet am ${when}`,
    disconnect: "Trennen",
    disconnectOne: (name) => `${name} trennen`,
    disconnectQuestion: (name) => `${name} trennen?`,
    disconnectEffect:
      "Das Gerät synchronisiert dann nicht mehr. Was es schon geladen hat, kann darauf bleiben.",
    disconnectAlso: (apps) => `Es öffnet dann auch ${apps} nicht mehr.`,
    server: "Serveradresse",
    username: "Benutzername",
    password: "App-Passwort",
    copy: "Kopieren",
    copyOne: (label) => `${label} kopieren`,
    copied: (label) => `${label} kopiert.`,
    copyFailed: (label) =>
      `${label}: Kopieren ging nicht. Markiere den Text und kopiere ihn.`,
    reachable: "Das Handy muss diese Adresse erreichen können, auch unterwegs.",
    onlyHere:
      "Ein Handy kann diese Adresse nicht verwenden, weil sie nur auf dem Server selbst funktioniert. Wer diesen Server betreibt, kann sie ändern.",
    notSecure:
      "Ein Handy kann diese Adresse nicht verwenden, weil sie nicht mit https beginnt. Wer diesen Server betreibt, kann sie ändern.",
    device: "Gerät",
    systems: { iphone: "iPhone", android: "Android", mac: "Mac" },
    iphone: (app, account) => [
      `Öffne auf dem iPhone „Einstellungen“, dann „Apps“, „${app}“ und „${account === "CardDAV" ? "Kontakteaccounts" : "Kalender-Accounts"}“.`,
      `Tippe auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „${account === "CardDAV" ? "CardDAV-Account hinzufügen" : "CalDAV-Account"}“.`,
      "Gib Serveradresse, Benutzername und App-Passwort ein und sichere den Account.",
    ],
    mac: (account) => [
      "Öffne auf dem Mac die Systemeinstellungen und dort „Internetaccounts“.",
      `Klicke auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „${account}-Account“.`,
      "Gib Benutzername, App-Passwort und Serveradresse ein. Wenn der Mac nach dem Accounttyp fragt, wähle „Manuell“.",
    ],
    androidNeeds: (account) =>
      `Android kann ${account} nicht von selbst und braucht dafür eine zusätzliche App.`,
    android: (app, account) => [
      `Installiere aus deinem App-Store eine App, die ${account} synchronisiert.`,
      "Füge in dieser App ein Konto mit Serveradresse, Benutzername und App-Passwort hinzu.",
      `Wähle „Private“ und „Household“ aus und lass die App synchronisieren. Beide erscheinen dann in der App „${app}“ auf deinem Handy.`,
    ],
    reminders: {
      iphone: [
        "Öffne auf dem iPhone „Einstellungen“, dann „Apps“, „Erinnerungen“ und „Erinnerungen-Accounts“.",
        "Tippe auf „Account hinzufügen“, dann auf „Andere“ und auf „CalDAV-Account“.",
        "Gib Serveradresse, Benutzername und App-Passwort ein. Schalte „Erinnerungen“ ein und sichere den Account.",
        "Deine Listen erscheinen in „Erinnerungen“ mit den Namen, die sie in Stube haben. Lehne ab, wenn das Gerät etwas zusammenführen oder hochladen will.",
      ],
      mac: [
        "Öffne auf dem Mac die Systemeinstellungen und dort „Internetaccounts“.",
        "Klicke auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „CalDAV-Account“.",
        "Gib Benutzername, App-Passwort und Serveradresse ein. Wenn der Mac nach dem Accounttyp fragt, wähle „Manuell“.",
        "Schalte „Erinnerungen“ ein. Dort erscheinen deine Listen mit den Namen, die sie in Stube haben. Lehne ab, wenn der Mac etwas zusammenführen oder hochladen will.",
      ],
      android: [
        "Installiere die Apps DAVx5 und Tasks.org. DAVx5 synchronisiert deine Listen, und Tasks.org zeigt sie an.",
        "Füge in DAVx5 ein Konto mit Serveradresse, Benutzername und App-Passwort hinzu.",
        "Wähle deine Listen aus und lass DAVx5 synchronisieren. Sie erscheinen dann in Tasks.org.",
      ],
    },
    use: (app, account) =>
      `Verwende in „${app}“ den Eintrag „Private“ für deine eigenen ${account === "CardDAV" ? "Kontakte" : "Termine"} und „Household“ für gemeinsame. Lehne ab, wenn das Gerät etwas zusammenführen oder hochladen will.`,
    check:
      "Speichere auf dem Gerät einen Testkontakt und sieh dann in Stube nach, ob er in „Private“ oder in „Household“ steht.",
    changeDefault: (app) =>
      `Wenn du das ändern willst, wähle in den Einstellungen von „${app}“ einen anderen Standardaccount.`,
  },
  deviceSetup: {
    intro:
      "Verbindet die Apps, die schon auf einem Gerät sind, zum Beispiel den Kalender. Du wählst aus, was sie zeigen, und tippst weder Adresse noch Passwort ein. Für Fotos und Dateien gibt es eigene Apps von Stube.",
    fromHere:
      "Ein Handy oder Tablet richtest du von hier aus mit einem Code ein. Auf einem Mac öffnest du diese Seite dort und wählst",
    here: "Dieses Gerät einrichten",
    other: "Anderes Gerät einrichten",
    otherAdvice:
      "Das andere Gerät scannt einen Code und zeigt die nächsten Schritte.",
    androidAdvice:
      "Die nächste Seite öffnet die App DAVx5. Alles ist dort schon eingetragen.",
    fileAdvice:
      "Auf der nächsten Seite bekommst du eine Datei für dieses Gerät und siehst, wie du sie installierst.",
    codeOf: (name) => `QR-Code zum Einrichten von ${name}`,
    scan: (name, until) =>
      `Scanne diesen Code mit der Kamera von ${name}. Er funktioniert einmal und gilt bis ${until}. Zeig ihn sonst niemandem: Er verbindet ein Gerät mit deinem Konto.`,
    expired: "Dieser Code ist abgelaufen.",
    beforeOther:
      "Ein iPhone oder iPad muss den Code in Safari öffnen. Ein Android-Handy braucht die App DAVx5, installiere sie also zuerst.",
    beforeAndroid:
      "Android braucht dafür eine zusätzliche App. Installiere zuerst die App DAVx5.",
    beforeFile:
      "Verwende Safari. Andere Browser bieten vielleicht nicht an, die Datei zu installieren.",
    removeOld:
      "Hast du eine der Apps unten früher schon von Hand auf dem Gerät eingerichtet? Dann entferne diesen Account dort zuerst. Sonst siehst du alles doppelt.",
    nameAdvice: "Du findest ihn in der Liste der verbundenen Handys.",
    replaces: (name) =>
      `${name} ist schon verbunden. Die neue Verbindung ersetzt die alte, sobald das Gerät sie verwendet. Für ein anderes Gerät gib einen anderen Namen ein.`,
    leftOut:
      "Eine App, die du weglässt, wird von diesem Gerät entfernt, wenn eine frühere Einrichtung sie dort hinzugefügt hat.",
    leftOutOther:
      "Auf iPhone, iPad und Mac wird eine App, die du weglässt, entfernt, wenn eine frühere Einrichtung sie dort hinzugefügt hat.",
    keeps: (name) =>
      `Eine Verbindung namens ${name} öffnet eine App, die du hier nicht ausgewählt hast, und bleibt deshalb bestehen. Du kannst sie in der Liste der verbundenen Handys trennen.`,
    newCode: "Neuen Code erstellen",
    showCode: "Code anzeigen",
    replaceAndShow: "Ersetzen und Code anzeigen",
    continue: "Weiter",
    replaceAndContinue: "Ersetzen und weiter",
  },
  roles: {
    owner: "Haushaltsleitung",
    admin: "Admin",
    member: "Mitglied",
    guest: "Gast",
    yours: (role) => `${role} (du)`,
  },
  households: {
    intro: "Die Haushalte, zu denen du gehörst.",
    list: "Deine Haushalte",
    current: "Aktuell",
    switch: "Wechseln",
    switchTo: (household) => `Zu ${household} wechseln`,
    members: (household) => `Mitglieder von ${household}`,
    membersAdvice:
      "Diese Rollen gelten nur in diesem Haushalt. Die Verwaltung des Servers ist davon getrennt.",
    new: "Neuer Haushalt",
    name: "Name des Haushalts",
    create: "Haushalt erstellen",
    created: (household) =>
      `${household} wurde erstellt. Du leitest diesen Haushalt.`,
    leaveEffect: (household) =>
      `Wenn du „${household}“ verlässt, hast du keinen Zugriff mehr auf die Inhalte dort.`,
    leave: "Verlassen",
    leaveOne: (household) => `${household} verlassen`,
    leaveQuestion: (household) =>
      `${household ?? "Diesen Haushalt"} verlassen?`,
    leaveToOther:
      "Du verlierst sofort den Zugriff auf die Inhalte, und Stube wechselt zu einem anderen Haushalt.",
    leaveLast:
      "Du verlierst sofort den Zugriff auf die Inhalte. Das ist dein einziger Haushalt, deshalb wirst du abgemeldet.",
    leavePrivate:
      "Wenn du nicht wieder beitrittst, werden dein privater Kalender, Kalender, die nur du siehst, deine privaten Kontakte und deine private Aufgabenliste nach 30 Tagen gelöscht. Bis dahin kann niemand sie lesen. Kalender, die du teilst, bleiben für alle, die sie sehen können.",
    leaveAction: "Haushalt verlassen",
    leftSwitch: (household) =>
      `Du hast ${household ?? "den Haushalt"} verlassen. Wechsle zu einem anderen Haushalt, um Stube weiter zu verwenden.`,
    leftSignOut: (household) =>
      `Du hast ${household ?? "den Haushalt"} verlassen. Melde dich zum Abschluss im Kontomenü ab.`,
  },
  storage: {
    intro: "So viel Platz verwendest du.",
    yours: "Dein Speicher",
    usedOf: (used, limit) => `${used} von ${limit} belegt`,
    used: (used) => `${used} belegt`,
    noLimit: "Für dein Konto gibt es kein Limit.",
    reserved: (size) => `${size} sind für laufende Uploads reserviert.`,
    full: "Dein Speicher ist voll.",
    nearlyFull: "Dein Speicher ist fast voll.",
    fullEffect:
      "Neue Uploads werden abgelehnt, bis wieder Platz ist oder du mehr Speicher bekommst.",
    largerRefused: (size) => `Eine Datei über ${size} wird abgelehnt.`,
    trashCounts:
      "Dateien im Papierkorb zählen mit, bis sie endgültig gelöscht sind.",
    household: "Haushalt",
    householdUsed: "Vom Haushalt belegt",
    householdReserved: "Für Uploads reserviert",
    householdQuota: "Speicher für den Haushalt",
    householdNoLimit: "Kein Limit",
  },
  appearance: {
    intro: "So sieht Stube auf deinem Schreibtisch aus und bewegt sich.",
    unsaved:
      "Dein Schreibtisch konnte nicht geladen werden. Deshalb gilt diese Auswahl nur, bis du die Seite neu lädst.",
    system: "System",
    systemAdvice: "Folgt den Einstellungen dieses Geräts.",
    theme: "Farben",
    light: "Hell",
    dark: "Dunkel",
    contrast: "Kontrast",
    moreContrast: "Mehr Kontrast",
    motion: "Bewegung",
    reduceMotion: "Weniger Bewegung",
    reduceMotionAdvice:
      "Fenster und Menüs werden eingeblendet und bewegen sich nicht.",
    dock: "Position des Docks",
    bottom: "Unten",
    left: "Links",
    right: "Rechts",
    elsewhere:
      "Die Darstellung lässt sich auf dem Schreibtisch von Stube ändern.",
  },
  language: {
    intro: "In dieser Sprache siehst du Stube im Web.",
    device: "Wie auf diesem Gerät",
    deviceAdvice: "Jedes Gerät verwendet seine eigene Sprache.",
    english: "English",
    german: "Deutsch (du)",
    formalGerman: "Deutsch (Sie)",
    progress:
      "Der Schreibtisch, die Einstellungen und die Verwaltung sind auch auf Deutsch. Die Apps sind noch auf Englisch und folgen mit späteren Updates.",
    later:
      "Gespeichert. Stube verwendet die Sprache, wenn du die Seite das nächste Mal lädst.",
  },
  data: {
    intro: "Nimm eine Kopie deiner Daten mit oder lösche dein Konto.",
    export: "Export",
    exportAdvice:
      "Ein ZIP-Archiv mit deinem Konto und allem, was du in diesem Haushalt gespeichert hast. Es ist ohne Stube lesbar. Du kannst es 7 Tage lang herunterladen.",
    exportMine: "Meine Daten exportieren",
    delete: "Konto löschen",
    deleteEffect:
      "Löscht dein Konto und meldet dich überall ab. Du verlässt alle Haushalte. Was du dort geteilt hast, bleibt im Haushalt. Wenn nur du einen Haushalt leitest, gib die Leitung vorher weiter oder lösche den Haushalt.",
    deleteQuestion: "Dein Konto löschen?",
    deleteFinal:
      "Das lässt sich nicht rückgängig machen. Exportiere deine Daten vorher, wenn du sie behalten willst.",
    deletePrivate:
      "Dein privater Kalender, Kalender, die nur du siehst, deine privaten Kontakte und deine private Aufgabenliste werden sofort gelöscht, in jedem Haushalt. Kalender, die du teilst, bleiben für alle, die sie sehen können.",
    typeToConfirm: (username) => `Gib zur Bestätigung ${username} ein`,
    deleted: "Dein Konto wurde gelöscht.",
    signedOut: "Du bist überall abgemeldet.",
    toSignIn: "Zur Anmeldung",
  },
  export: {
    preparing: "Der Export wird vorbereitet …",
    download: "Export herunterladen",
    failed: "Der Export ging nicht. Versuche es später noch einmal.",
  },
};
