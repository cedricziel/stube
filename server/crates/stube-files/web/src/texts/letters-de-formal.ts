import { letters as du } from "./letters-de.ts";
import type { LettersTexts } from "./letters-en.ts";

/** The list of all letters and bills in German with "Sie": only the texts that differ. */
export const letters: LettersTexts = {
  ...du,
  inBrowser: "Öffnen Sie „Dateien“ im Browser, um diese Liste herunterzuladen.",
  cut: (most, download, year) =>
    du.cut(most, download, year).replace("Wähle ein", "Wählen Sie ein"),
  nothing: {
    ...du.nothing,
    about: "Versuchen Sie es mit einem anderen Jahr oder anderen Wörtern.",
  },
  none: {
    ...du.none,
    about:
      "Hier stehen Briefe, die Sie mit „Unterlagen hinzufügen“ hochladen. Damit eine andere Datei hier steht, fügen Sie unter „Details“ ihren Absender, ihr Datum oder ihren Betrag hinzu.",
  },
  notSaved:
    "Die Liste konnte nicht bis zum Ende gelesen werden. Deshalb wurde keine Datei gespeichert. Versuchen Sie es noch einmal.",
  couldNotSave:
    "Die Liste konnte nicht gespeichert werden. Versuchen Sie es noch einmal.",
  tooLarge: (year) =>
    year
      ? "Die Liste ist zu groß, um sie hier zu speichern. Öffnen Sie „Dateien“ im Browser, um sie herunterzuladen."
      : "Die Liste ist zu groß, um sie hier zu speichern. Wählen Sie ein Jahr, um sie kleiner zu machen, oder öffnen Sie „Dateien“ im Browser, um sie herunterzuladen.",
  form: {
    ...du.form,
    refused:
      "Sie können zu diesem Brief keine Angaben hinzufügen. Vielleicht wurde er inzwischen geändert.",
    sureAbout: (name) =>
      `Was Sie zu „${name}“ eingegeben haben, ist nicht gespeichert.`,
  },
};
