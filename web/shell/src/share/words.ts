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
