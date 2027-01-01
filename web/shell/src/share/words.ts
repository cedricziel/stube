const count = (files: number): string =>
  files === 1 ? "1 file" : `${String(files)} files`;
const dateien = (files: number): string =>
  files === 1 ? "1 Datei" : `${String(files)} Dateien`;
const arrived = (files: number): string =>
  `${dateien(files)} ${files === 1 ? "ist" : "sind"}`;

/**
 * The words of the frame around a link, in German and English (spec `public-share-page`).
 * The frame speaks the language of what it shows: until that is known it follows the browser,
 * and afterwards it stays English around content that is English only.
 */
const en = {
  openingTitle: "Opening your link",
  checking: "Checking the link…",
  opening: "Opening your link…",
  deadTitle: "This link does not work",
  dead: "Open it again from the message you got. If it still does not work, ask the person who sent it for a new one.",
  askAgain: "Ask the person who sent it to you for a new one.",
  reopenTitle: "Open your link again",
  reopen:
    "To keep your link private, this page does not remember it. Open it again from the message you got.",
  passwordTitle: "Password needed",
  password:
    "This link has a password. The person who sent it can tell you what it is.",
  passwordLabel: "Password for this link",
  continue: "Continue",
  wrongPassword: "That password is not right. Try again.",
  failedTitle: "Could not open the link",
  checkConnection: "Check your connection, then try again.",
  tryAgain: "Try again",
  busyTitle: "Please wait",
  tooMany: "Too many tries.",
  waitMinutes: "Wait a few minutes, then try again.",
  tryNow: "You can try again now.",
  tryIn: (minutes: number) =>
    `Try again in ${minutes === 1 ? "a minute" : `${String(minutes)} minutes`}.`,
  shared: "Shared with you",
  sharedBy: "Somebody shared this with you.",
  lookAndDownload: "You can look and download.",
  download: "You can download it.",
  didNotLoad: "This did not load",
  closed: "You can close this tab.",
  tooManyRequests: "Too many requests just now. Try again in a minute.",
  /** Said around short messages, as in the member's desktop. */
  toasts: { label: "Notices", dismiss: "Dismiss" },
  /** An upload link, once it is open. */
  upload: {
    title: "Add files",
    about: "You can add photos and files here.",
    choose: "Choose photos or files",
    chooseOthers: "Choose others",
    note: "Each file can be up to 100 MB. Only people with access to the destination folder can see what you send.",
    send: (files: number) => `Send ${count(files)}`,
    sending: (file: number, files: number) =>
      `Sending ${String(file)} of ${String(files)}…`,
    progress: "Sending files",
    waiting: "Continuing in a moment…",
    sent: (files: number) => `Done, thank you. ${count(files)} arrived.`,
    addMore: "Add more",
    full: "There is no space left for this upload. Tell the person who sent you the link.",
    sentBefore: (files: number) => `${count(files)} arrived before that.`,
    /** `over`: the other files have been sent. */
    tooLarge: (name: string, over: boolean) =>
      `${name} is larger than 100 MB and ${over ? "was not" : "won't be"} sent. Choose a smaller copy of it.`,
    rejected: (name: string) =>
      `${name} was not accepted. Rename it or choose another file.`,
    busy: "It is busy right now. Wait a minute, then press Send again.",
    away: "Storage is not available right now. Try again later.",
    lost: "The connection was lost. Check it, then press Send again.",
  },
};

const de: typeof en = {
  openingTitle: "Link wird geöffnet",
  checking: "Link wird geprüft …",
  opening: "Link wird geöffnet …",
  deadTitle: "Dieser Link funktioniert nicht",
  dead: "Öffne ihn noch einmal aus der Nachricht, die du bekommen hast. Wenn er dann immer noch nicht funktioniert, bitte die Person, die ihn geschickt hat, um einen neuen.",
  askAgain: "Bitte die Person, die ihn geschickt hat, um einen neuen.",
  reopenTitle: "Öffne deinen Link noch einmal",
  reopen:
    "Damit dein Link privat bleibt, merkt sich diese Seite ihn nicht. Öffne ihn noch einmal aus der Nachricht, die du bekommen hast.",
  passwordTitle: "Passwort erforderlich",
  password:
    "Dieser Link ist mit einem Passwort geschützt. Die Person, die ihn geschickt hat, kann es dir sagen.",
  passwordLabel: "Passwort für diesen Link",
  continue: "Weiter",
  wrongPassword: "Das Passwort stimmt nicht. Versuche es noch einmal.",
  failedTitle: "Der Link konnte nicht geöffnet werden",
  checkConnection: "Prüfe deine Verbindung und versuche es noch einmal.",
  tryAgain: "Noch einmal versuchen",
  busyTitle: "Bitte warte",
  tooMany: "Zu viele Versuche.",
  waitMinutes: "Warte ein paar Minuten und versuche es dann noch einmal.",
  tryNow: "Du kannst es jetzt noch einmal versuchen.",
  tryIn: (minutes: number) =>
    `Versuche es in ${minutes === 1 ? "einer Minute" : `${String(minutes)} Minuten`} noch einmal.`,
  shared: "Mit dir geteilt",
  sharedBy: "Jemand hat das mit dir geteilt.",
  lookAndDownload: "Du kannst es ansehen und herunterladen.",
  download: "Du kannst es herunterladen.",
  didNotLoad: "Das konnte nicht geladen werden",
  closed: "Du kannst diesen Tab schließen.",
  tooManyRequests:
    "Gerade zu viele Anfragen. Versuche es in einer Minute noch einmal.",
  toasts: { label: "Hinweise", dismiss: "Schließen" },
  upload: {
    title: "Dateien hinzufügen",
    about: "Hier kannst du Fotos und Dateien hinzufügen.",
    choose: "Fotos oder Dateien auswählen",
    chooseOthers: "Andere auswählen",
    note: "Jede Datei darf bis zu 100 MB groß sein. Nur wer Zugriff auf den Zielordner hat, kann sehen, was du sendest.",
    send: (files) => `${dateien(files)} senden`,
    sending: (file, files) =>
      `${String(file)} von ${String(files)} wird gesendet …`,
    progress: "Dateien werden gesendet",
    waiting: "Es geht gleich weiter …",
    sent: (files) => `Fertig, danke. ${arrived(files)} angekommen.`,
    addMore: "Weitere hinzufügen",
    full: "Für diese Dateien ist kein Platz mehr. Sag der Person Bescheid, die dir den Link geschickt hat.",
    sentBefore: (files) => `${arrived(files)} vorher noch angekommen.`,
    tooLarge: (name, over) =>
      `„${name}“ ist größer als 100 MB und ${over ? "wurde" : "wird"} nicht gesendet. Wähle eine kleinere Kopie.`,
    rejected: (name) =>
      `„${name}“ wurde nicht angenommen. Benenne die Datei um oder wähle eine andere.`,
    busy: "Gerade ist viel los. Warte eine Minute und sende dann noch einmal.",
    away: "Der Speicher ist gerade nicht verfügbar. Versuche es später noch einmal.",
    lost: "Die Verbindung ist abgebrochen. Prüfe sie und sende dann noch einmal.",
  },
};

export type Language = "de" | "en";

export const browserLanguage = (): Language =>
  /^de(-|$)/i.test(navigator.language) ? "de" : "en";

export const words = (language: Language): typeof en =>
  language === "de" ? de : en;

const isPhoto = (object: string): boolean =>
  object.startsWith("stube:photos:asset:");

/** Whether the module shows this object in the browser's language. Files and photos do. */
export const translated = (object: string): boolean =>
  isPhoto(object) || object.startsWith("stube:files:");

/**
 * What a guest can do with this object. A photo may turn out to be over or without a picture, so
 * its page promises nothing. Not every file can be shown, so a file promises its download only.
 */
export const promise = (object: string, w: typeof en): string =>
  isPhoto(object)
    ? ""
    : object.startsWith("stube:files:file:")
      ? w.download
      : w.lookAndDownload;
