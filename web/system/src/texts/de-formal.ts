import { de } from "./de.ts";
import type { Texts } from "./index.ts";

const server = de.problems.server;

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  problems: {
    ...de.problems,
    server: server && {
      ...server,
      known: {
        ...server.known,
        unauthenticated: {
          title: "Sie sind nicht mehr angemeldet",
          detail: "Melden Sie sich an und versuchen Sie es noch einmal.",
        },
        "step-up-required": {
          title: "Bestätigen Sie zuerst, dass Sie es sind",
          detail:
            "Melden Sie sich noch einmal an und versuchen Sie es dann erneut.",
        },
        "precondition-failed": {
          title: "Das wurde inzwischen geändert",
          detail:
            "Jemand hat das inzwischen geändert. Sehen Sie es sich an und versuchen Sie es noch einmal.",
        },
        "rate-limited": {
          title: "Zu oft versucht",
          detail:
            "Warten Sie einen Moment und versuchen Sie es dann noch einmal.",
        },
        "not-ready": {
          title: "Stube startet noch",
          detail: "Versuchen Sie es in einer Minute noch einmal.",
        },
        internal: {
          title: "Auf dem Server ist etwas schiefgegangen",
          detail:
            "Auf dem Server ist etwas schiefgegangen. Versuchen Sie es später noch einmal.",
        },
      },
    },
  },
  settings: {
    ...de.settings,
    groups: { ...de.settings.groups, you: "Sie" },
  },
  profile: {
    ...de.profile,
    intro: "So sieht Sie Ihr Haushalt.",
    unverified: "Nicht bestätigt. Ein Admin Ihres Haushalts kann sie ändern.",
  },
  sessions: {
    ...de.sessions,
    intro: "Hier sind Sie gerade angemeldet.",
    everywhereAdvice:
      "Melden Sie Ihre anderen Geräte auf einmal ab. Sie entscheiden, ob dieses angemeldet bleibt.",
    othersSignedOut: "Ihre anderen Geräte wurden abgemeldet.",
    unsaved: (count) =>
      `Text in ${count === 1 ? "1 Notiz" : `${String(count)} Notizen`} ist nur auf diesem Gerät. Beim Abmelden wird er gelöscht. Um ihn zu behalten, brechen Sie ab und öffnen Sie zuerst Notizen.`,
  },
  security: {
    intro: "Damit zeigen Sie beim Anmelden, dass Sie es sind.",
  },
  passkeys: {
    ...de.passkeys,
    maybeCopied:
      "Dieser Passkey wurde vielleicht kopiert. Entfernen Sie ihn, wenn Sie ihn nicht selbst kopiert haben.",
    nameAdvice: "Hilft Ihnen, Ihre Passkeys zu unterscheiden, etwa „Handy“.",
    exists: "Dieses Gerät hat schon einen Passkey für Ihr Konto.",
    removeEffect: "Sie können sich damit nicht mehr anmelden.",
  },
  password: {
    ...de.password,
    intro:
      "Zu einem Passwort gehört immer ein Code aus einer Authenticator-App. Wenn Sie beides neu einrichten, gilt das bisherige nicht mehr.",
    scan: "Öffnen Sie Ihre Authenticator-App und scannen Sie den QR-Code, oder geben Sie den Schlüssel von Hand ein. Tragen Sie dann die 6-stellige Zahl ein, die die App zeigt.",
    qrCode: "QR-Code für Ihre Authenticator-App",
    keyCopyFailed:
      "Kopieren ging nicht. Markieren Sie stattdessen den Schlüssel.",
  },
  recoveryCodes: {
    ...de.recoveryCodes,
    intro:
      "Mit einem Wiederherstellungscode melden Sie sich an, wenn Sie weder Passkey noch Authenticator-App zur Hand haben.",
    none: "Sie haben keine Wiederherstellungscodes. Ohne sie kommen Sie vielleicht nicht mehr in Ihr Konto, wenn Sie Ihren Passkey oder Ihre Authenticator-App verlieren.",
    once: "Die Codes sind nur jetzt zu sehen. Bewahren Sie sie sicher auf. Mit jedem können Sie sich einmal anmelden.",
    copyFailed:
      "Die Codes konnten nicht kopiert werden. Markieren Sie sie und kopieren Sie sie.",
    createEffect:
      "Ihre bisherigen Wiederherstellungscodes funktionieren dann nicht mehr.",
  },
  access: {
    ...de.access,
    intro: "Zugänge für Apps und Skripte, die in Ihrem Namen handeln.",
  },
  appPasswords: {
    ...de.appPasswords,
    intro:
      "Apps, die sich nicht mit einem Passkey anmelden können, etwa für Musik oder Kalender, verwenden ein App-Passwort. Erstellen Sie für jedes Gerät ein eigenes, damit Sie es einzeln widerrufen können.",
    describe:
      "Geben Sie dem Gerät einen Namen und wählen Sie, welche Apps es verwenden darf.",
    once: "Das Passwort ist nur jetzt zu sehen. Geben Sie es zusammen mit Ihrem Benutzernamen in der App ein.",
    unconfirmed: (name, revoke) =>
      `Der Server hat das App-Passwort für ${name} nicht bestätigt. Vielleicht gibt es jetzt eines, das niemand verwendet. Wenn es in dieser Liste steht, wählen Sie „${revoke}“ und erstellen Sie ein neues.`,
    slow: "Es gibt noch keine Antwort. Sie können warten oder abbrechen. Wenn Sie abbrechen, gibt es vielleicht ein App-Passwort, das niemand verwendet.",
    copyFailed:
      "Das Passwort konnte nicht kopiert werden. Markieren Sie es und kopieren Sie es.",
  },
  tokens: {
    ...de.tokens,
    intro:
      "Skripte und Werkzeuge greifen mit einem Token in Ihrem Namen auf die API von Stube zu, und zwar in diesem Haushalt. Ein Token läuft ab. Widerrufen Sie ihn, sobald Sie ihn nicht mehr brauchen.",
    describe: "Geben Sie dem Token einen Namen und wählen Sie, was er darf.",
    once: "Der Token ist nur jetzt zu sehen. Speichern Sie ihn dort, wo das Skript oder Werkzeug ihn liest.",
    copyFailed:
      "Der Token konnte nicht kopiert werden. Markieren Sie ihn und kopieren Sie ihn.",
  },
  phone: {
    ...de.phone,
    byHandAdvice:
      "Erstellen Sie ein App-Passwort für das Handy. Geben Sie es dort dann mit diesen Werten ein.",
    describe:
      "Geben Sie dem Handy einen Namen, damit Sie es einzeln trennen können.",
    once: "Das Passwort ist nur jetzt zu sehen. Geben Sie es mit den anderen Werten auf dem Handy ein.",
    copyFailed: (label) =>
      `${label}: Kopieren ging nicht. Markieren Sie den Text und kopieren Sie ihn.`,
    iphone: (app, account) => [
      `Öffnen Sie auf dem iPhone „Einstellungen“, dann „Apps“, „${app}“ und „${account === "CardDAV" ? "Kontakteaccounts" : "Kalender-Accounts"}“.`,
      `Tippen Sie auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „${account === "CardDAV" ? "CardDAV-Account hinzufügen" : "CalDAV-Account"}“.`,
      "Geben Sie Serveradresse, Benutzername und App-Passwort ein und sichern Sie den Account.",
    ],
    mac: (account) => [
      "Öffnen Sie auf dem Mac die Systemeinstellungen und dort „Internetaccounts“.",
      `Klicken Sie auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „${account}-Account“.`,
      "Geben Sie Benutzername, App-Passwort und Serveradresse ein. Wenn der Mac nach dem Accounttyp fragt, wählen Sie „Manuell“.",
    ],
    android: (app, account) => [
      `Installieren Sie aus Ihrem App-Store eine App, die ${account} synchronisiert.`,
      "Fügen Sie in dieser App ein Konto mit Serveradresse, Benutzername und App-Passwort hinzu.",
      `Wählen Sie „Private“ und „Household“ aus und lassen Sie die App synchronisieren. Beide erscheinen dann in der App „${app}“ auf Ihrem Handy.`,
    ],
    reminders: {
      iphone: [
        "Öffnen Sie auf dem iPhone „Einstellungen“, dann „Apps“, „Erinnerungen“ und „Erinnerungen-Accounts“.",
        "Tippen Sie auf „Account hinzufügen“, dann auf „Andere“ und auf „CalDAV-Account“.",
        "Geben Sie Serveradresse, Benutzername und App-Passwort ein. Schalten Sie „Erinnerungen“ ein und sichern Sie den Account.",
        "Ihre Listen erscheinen in „Erinnerungen“ mit den Namen, die sie in Stube haben. Lehnen Sie ab, wenn das Gerät etwas zusammenführen oder hochladen will.",
      ],
      mac: [
        "Öffnen Sie auf dem Mac die Systemeinstellungen und dort „Internetaccounts“.",
        "Klicken Sie auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „CalDAV-Account“.",
        "Geben Sie Benutzername, App-Passwort und Serveradresse ein. Wenn der Mac nach dem Accounttyp fragt, wählen Sie „Manuell“.",
        "Schalten Sie „Erinnerungen“ ein. Dort erscheinen Ihre Listen mit den Namen, die sie in Stube haben. Lehnen Sie ab, wenn der Mac etwas zusammenführen oder hochladen will.",
      ],
      android: [
        "Installieren Sie die Apps DAVx5 und Tasks.org. DAVx5 synchronisiert Ihre Listen, und Tasks.org zeigt sie an.",
        "Fügen Sie in DAVx5 ein Konto mit Serveradresse, Benutzername und App-Passwort hinzu.",
        "Wählen Sie Ihre Listen aus und lassen Sie DAVx5 synchronisieren. Sie erscheinen dann in Tasks.org.",
      ],
    },
    use: (app, account) =>
      `Verwenden Sie in „${app}“ den Eintrag „Private“ für Ihre eigenen ${account === "CardDAV" ? "Kontakte" : "Termine"} und „Household“ für gemeinsame. Lehnen Sie ab, wenn das Gerät etwas zusammenführen oder hochladen will.`,
    check:
      "Speichern Sie auf dem Gerät einen Testkontakt und sehen Sie dann in Stube nach, ob er in „Private“ oder in „Household“ steht.",
    changeDefault: (app) =>
      `Wenn Sie das ändern wollen, wählen Sie in den Einstellungen von „${app}“ einen anderen Standardaccount.`,
  },
  deviceSetup: {
    ...de.deviceSetup,
    intro:
      "Verbindet die Apps, die schon auf einem Gerät sind, zum Beispiel den Kalender. Sie wählen aus, was sie zeigen, und tippen weder Adresse noch Passwort ein. Für Fotos und Dateien gibt es eigene Apps von Stube.",
    fromHere:
      "Ein Handy oder Tablet richten Sie von hier aus mit einem Code ein. Auf einem Mac öffnen Sie diese Seite dort und wählen",
    fileAdvice:
      "Auf der nächsten Seite bekommen Sie eine Datei für dieses Gerät und sehen, wie Sie sie installieren.",
    scan: (name, until) =>
      `Scannen Sie diesen Code mit der Kamera von ${name}. Er funktioniert einmal und gilt bis ${until}. Zeigen Sie ihn sonst niemandem: Er verbindet ein Gerät mit Ihrem Konto.`,
    beforeOther:
      "Ein iPhone oder iPad muss den Code in Safari öffnen. Ein Android-Handy braucht die App DAVx5, installieren Sie sie also zuerst.",
    beforeAndroid:
      "Android braucht dafür eine zusätzliche App. Installieren Sie zuerst die App DAVx5.",
    beforeFile:
      "Verwenden Sie Safari. Andere Browser bieten vielleicht nicht an, die Datei zu installieren.",
    removeOld:
      "Haben Sie eine der Apps unten früher schon von Hand auf dem Gerät eingerichtet? Dann entfernen Sie diesen Account dort zuerst. Sonst sehen Sie alles doppelt.",
    nameAdvice: "Sie finden ihn in der Liste der verbundenen Handys.",
    replaces: (name) =>
      `${name} ist schon verbunden. Die neue Verbindung ersetzt die alte, sobald das Gerät sie verwendet. Für ein anderes Gerät geben Sie einen anderen Namen ein.`,
    leftOut:
      "Eine App, die Sie weglassen, wird von diesem Gerät entfernt, wenn eine frühere Einrichtung sie dort hinzugefügt hat.",
    leftOutOther:
      "Auf iPhone, iPad und Mac wird eine App, die Sie weglassen, entfernt, wenn eine frühere Einrichtung sie dort hinzugefügt hat.",
    keeps: (name) =>
      `Eine Verbindung namens ${name} öffnet eine App, die Sie hier nicht ausgewählt haben, und bleibt deshalb bestehen. Sie können sie in der Liste der verbundenen Handys trennen.`,
  },
  roles: { ...de.roles, yours: (role) => `${role} (Sie)` },
  households: {
    ...de.households,
    intro: "Die Haushalte, zu denen Sie gehören.",
    list: "Ihre Haushalte",
    created: (household) =>
      `${household} wurde erstellt. Sie leiten diesen Haushalt.`,
    leaveEffect: (household) =>
      `Wenn Sie „${household}“ verlassen, haben Sie keinen Zugriff mehr auf die Inhalte dort.`,
    leaveToOther:
      "Sie verlieren sofort den Zugriff auf die Inhalte, und Stube wechselt zu einem anderen Haushalt.",
    leaveLast:
      "Sie verlieren sofort den Zugriff auf die Inhalte. Das ist Ihr einziger Haushalt, deshalb werden Sie abgemeldet.",
    leavePrivate:
      "Wenn Sie nicht wieder beitreten, werden Ihr privater Kalender, Kalender, die nur Sie sehen, Ihre privaten Kontakte und Ihre private Aufgabenliste nach 30 Tagen gelöscht. Bis dahin kann niemand sie lesen. Kalender, die Sie teilen, bleiben für alle, die sie sehen können.",
    leftSwitch: (household) =>
      `Sie haben ${household ?? "den Haushalt"} verlassen. Wechseln Sie zu einem anderen Haushalt, um Stube weiter zu verwenden.`,
    leftSignOut: (household) =>
      `Sie haben ${household ?? "den Haushalt"} verlassen. Melden Sie sich zum Abschluss im Kontomenü ab.`,
  },
  storage: {
    ...de.storage,
    intro: "So viel Platz verwenden Sie.",
    yours: "Ihr Speicher",
    noLimit: "Für Ihr Konto gibt es kein Limit.",
    full: "Ihr Speicher ist voll.",
    nearlyFull: "Ihr Speicher ist fast voll.",
    fullEffect:
      "Neue Uploads werden abgelehnt, bis wieder Platz ist oder Sie mehr Speicher bekommen.",
  },
  appearance: {
    ...de.appearance,
    intro: "So sieht Stube auf Ihrem Schreibtisch aus und bewegt sich.",
    unsaved:
      "Ihr Schreibtisch konnte nicht geladen werden. Deshalb gilt diese Auswahl nur, bis Sie die Seite neu laden.",
  },
  language: {
    ...de.language,
    intro: "In dieser Sprache sehen Sie Stube im Web.",
    later:
      "Gespeichert. Stube verwendet die Sprache, wenn Sie die Seite das nächste Mal laden.",
  },
  data: {
    ...de.data,
    intro: "Nehmen Sie eine Kopie Ihrer Daten mit oder löschen Sie Ihr Konto.",
    exportAdvice:
      "Ein ZIP-Archiv mit Ihrem Konto und allem, was Sie in diesem Haushalt gespeichert haben. Es ist ohne Stube lesbar. Sie können es 7 Tage lang herunterladen.",
    deleteEffect:
      "Löscht Ihr Konto und meldet Sie überall ab. Sie verlassen alle Haushalte. Was Sie dort geteilt haben, bleibt im Haushalt. Wenn nur Sie einen Haushalt leiten, geben Sie die Leitung vorher weiter oder löschen Sie den Haushalt.",
    deleteQuestion: "Ihr Konto löschen?",
    deleteFinal:
      "Das lässt sich nicht rückgängig machen. Exportieren Sie Ihre Daten vorher, wenn Sie sie behalten wollen.",
    deletePrivate:
      "Ihr privater Kalender, Kalender, die nur Sie sehen, Ihre privaten Kontakte und Ihre private Aufgabenliste werden sofort gelöscht, in jedem Haushalt. Kalender, die Sie teilen, bleiben für alle, die sie sehen können.",
    typeToConfirm: (username) => `Geben Sie zur Bestätigung ${username} ein`,
    deleted: "Ihr Konto wurde gelöscht.",
    signedOut: "Sie sind überall abgemeldet.",
  },
  export: {
    ...de.export,
    failed: "Der Export ging nicht. Versuchen Sie es später noch einmal.",
  },
};
