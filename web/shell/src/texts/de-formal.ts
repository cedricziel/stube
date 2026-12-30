import { de } from "./de.ts";
import type { Texts } from "./index.ts";

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  home: { ...de.home, recent: "Machen Sie weiter, wo Sie waren" },
  launcher: {
    ...de.launcher,
    photosReading: "Ihre Fotos werden noch gelesen. Einige können hier fehlen.",
  },
  desktop: {
    ...de.desktop,
    noAppsAdmin:
      "In diesem Haushalt gibt es noch keine Apps. Schalten Sie in der Verwaltung welche ein und laden Sie Stube dann neu.",
    noAppsMember:
      "In diesem Haushalt gibt es noch keine Apps. Bitten Sie einen Admin des Haushalts, welche einzuschalten.",
  },
  window: {
    ...de.window,
    limit: (most) =>
      `Mehr als ${String(most)} Fenster gehen nicht. Schließen Sie eines, um ein neues zu öffnen.`,
  },
  opening: {
    ...de.opening,
    finishFirst:
      "Schließen Sie Ihre Eingabe in diesem Fenster ab und versuchen Sie es dann erneut.",
    turnedOffAdvice:
      "Sie ist in diesem Haushalt nicht mehr eingeschaltet. Das Fenster schließt sich, sobald Sie es benutzen.",
  },
  account: {
    ...de.account,
    otherTabs:
      "Andere Tabs mit Stube in diesem Browser starten neu. Sichern Sie dort vorher, was noch nicht gespeichert ist.",
    unsavedElsewhere: (count) =>
      `${count === 1 ? "1 Notiz ist" : `${String(count)} Notizen sind`} in einem anderen Haushalt. Wechseln Sie zuerst dorthin, um den Text zu speichern.`,
    notDeleted:
      "Sie sind abgemeldet, aber der ungespeicherte Text ließ sich nicht löschen. Löschen Sie in diesem Browser die Daten für diese Adresse.",
  },
  notifications: {
    ...de.notifications,
    refused: "Das ging nicht. Versuchen Sie es noch einmal.",
    unopened: "Das ließ sich nicht öffnen. Versuchen Sie es noch einmal.",
    choose: "Worüber möchten Sie informiert werden?",
  },
  reauth: {
    ...de.reauth,
    waitingAdvice:
      "Stube wartet auf das Anmeldefenster. Wenn Sie es geschlossen haben, brechen Sie ab und versuchen Sie es noch einmal.",
    allowAdvice: (app) => `Ihre Anmeldung umfasst ${app} noch nicht.`,
    confirm: "Sind Sie es?",
  },
  shortcuts: {
    ...de.shortcuts,
    note: (launcher) =>
      `Während Sie in ein Textfeld schreiben, wirken nur ${launcher}, F6 und Escape.`,
  },
  backup: {
    ...de.backup,
    fullAdvice: "Schaffen Sie dort Platz oder wählen Sie ein anderes Ziel.",
    failingAdvice: "Sehen Sie im Protokoll des Sicherungsdienstes nach.",
    stoppedAdvice: "Prüfen Sie, ob der Sicherungsdienst läuft.",
  },
};
