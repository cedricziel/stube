/** One album's page in German, in the words of the phone app: "du", then where "Sie" differs. */
import type { AlbumPageTexts } from "./album-en.ts";

const number = (count: number): string =>
  new Intl.NumberFormat("de").format(count);

/** The words that address the person. */
interface Address {
  readonly du: string;
  readonly dir: string;
  readonly see: string;
  readonly added: string;
  readonly retry: string;
}

const informal: Address = {
  du: "du",
  dir: "dir",
  see: "siehst du",
  added: "du hinzugefügt hast",
  retry: "Versuche es noch einmal.",
};
const formal: Address = {
  du: "Sie",
  dir: "Ihnen",
  see: "sehen Sie",
  added: "Sie hinzugefügt haben",
  retry: "Versuchen Sie es noch einmal.",
};

function words(to: Address): AlbumPageTexts {
  const polite = to === formal;
  const everyoneName = "Alle im Haushalt";
  const changed = "Das Album wurde inzwischen woanders geändert.";
  return {
    title: "Album",
    back: "Zurück zu den Alben",
    moreActions: "Weitere Aktionen für das Album",
    loading: "Album wird geladen",
    loadFailed: "Das Album konnte nicht geladen werden",
    unavailable: "Dieses Album ist nicht verfügbar",
    saved: "Album gespeichert",
    reordered:
      "Die Reihenfolge dieses Albums wurde geändert. Es wird von vorn angezeigt.",
    added: (count) =>
      count === 1
        ? "1 Foto hinzugefügt."
        : `${number(count)} Fotos hinzugefügt.`,
    left: (title) =>
      `${polite ? "Sie haben" : "Du hast"} ${title === undefined ? "das Album" : `„${title}“`} verlassen`,
    you: to.dir,
    someone: "jemandem, der nicht mehr dabei ist",
    sharedBy: (name) => `Geteilt von ${name}`,
    empty: {
      owner: "Hier erscheinen Fotos, die zu diesem Album hinzugefügt werden.",
      contributor:
        "Hier erscheinen Fotos, die zu diesem Album hinzugefügt werden.",
      viewer: "Hier erscheinen Fotos, die in diesem Album geteilt werden.",
    },
    everyone: "Alle",
    withEveryone: "Mit allen im Haushalt geteilt",
    withPeople: (people) =>
      `Mit ${new Intl.ListFormat("de").format(people)} geteilt`,
    contents: {
      photos: (count) => (count === 1 ? "Foto" : "Fotos"),
      videos: (count) => (count === 1 ? "Video" : "Videos"),
    },
    edit: {
      title: "Album bearbeiten",
      name: "Name des Albums",
      description: "Beschreibung",
      sort: "Reihenfolge der Fotos",
      sorts: {
        taken_desc: "Neueste Fotos zuerst",
        taken_asc: "Älteste Fotos zuerst",
        added_desc: "Zuletzt hinzugefügte zuerst",
      },
      elsewhere: (value) => `Woanders geändert zu „${value}“`,
      sortElsewhere: (value) =>
        `Die Reihenfolge wurde woanders geändert zu „${value}“`,
      cancel: "Abbrechen",
      save: "Speichern",
      savedPartly: `Gespeichert. ${polite ? "Ihre" : "Deine"} neueren Änderungen sind noch nicht gespeichert.`,
      stale: `${changed} ${polite ? "Prüfen Sie es und speichern Sie" : "Prüfe es und speichere"} noch einmal.`,
      notReloaded: `${changed} ${to.retry}`,
      gone: "Dieses Album ist nicht mehr verfügbar",
      failed: `Das Album konnte nicht geändert werden. ${to.retry}`,
    },
    leave: {
      title: "Album verlassen",
      checking: "Es wird geprüft, wie das Album geteilt ist",
      cancel: "Abbrechen",
      confirm: "Verlassen",
      failed: `Das Album konnte nicht verlassen werden. ${to.retry}`,
      question: (title, lost, behind) => {
        const said = [
          `„${title}“ verlassen?`,
          `Danach ${to.see} es nicht mehr.`,
        ];
        if (lost === "some" || lost > 0) {
          const photos =
            lost === "some"
              ? "Fotos, die"
              : lost === 1
                ? "Das Foto, das"
                : `Die ${number(lost)} Fotos, die`;
          said.push(
            behind
              ? `${photos} ${to.added}, sehen andere dann nicht mehr.`
              : `${photos} ${to.added}, sehen andere erst wieder, wenn das Album noch einmal mit ${to.dir} geteilt wird.`,
          );
        }
        if (behind)
          said.push(
            `Niemand kann es noch einmal mit ${to.dir} teilen. Das lässt sich nicht rückgängig machen.`,
          );
        return said.join(" ");
      },
    },
    share: {
      title: (title) => `„${title}“ teilen`,
      looking: "Ansehen",
      adding: "Ansehen und hinzufügen",
      intro: (adding) => {
        const who = `Personen, mit denen ${to.du} teil${polite ? "en" : "st"}, können die Fotos und Videos ansehen`;
        return adding
          ? `${who}. Mit „Ansehen und hinzufügen“ können sie auch eigene hinzufügen und diese wieder entfernen.`
          : `${who}, aber keine hinzufügen, ändern oder entfernen.`;
      },
      backup:
        "Wenn die Sicherung eines Handys oder Tablets dieses Album füllt, werden auch neue Fotos und Videos hinzugefügt und geteilt, mit ihrem Aufnahmeort.",
      done: "Fertig",
      stopThroughEveryone: (who, losesAdding) =>
        `Nicht mehr mit ${who} teilen? Das Album bleibt über „${everyoneName}“ sichtbar.${losesAdding ? " Fotos hinzufügen geht dann nicht mehr." : ""}`,
      stopEveryone: `Nicht mehr mit allen im Haushalt teilen? Personen, die ${to.du} einzeln ausgewählt ${polite ? "haben" : "hast"}, behalten das Album. Die anderen verlieren es, und was sie hinzugefügt haben, ist nicht mehr zu sehen. Schon gespeicherte Kopien bleiben ihnen.`,
      stop: (who) =>
        `Nicht mehr mit ${who} teilen? Wer keinen Zugriff mehr hat, sieht das Album nicht mehr. Fotos, die diese Personen hinzugefügt haben, sehen auch die anderen nicht mehr. Schon gespeicherte Kopien bleiben ihnen.`,
      notShown: (count) => {
        if (count < 1) return "Andere sehen alle Fotos in diesem Album.";
        const only = `Andere sehen nur Fotos, die ${to.du} bearbeiten ${polite ? "können" : "kannst"} und nicht ausgeblendet ${polite ? "haben" : "hast"}.`;
        return count === 1
          ? `1 Foto ist für andere nicht zu sehen. ${only}`
          : `${number(count)} Fotos sind für andere nicht zu sehen. ${only}`;
      },
    },
  };
}

export const albumPageDe: AlbumPageTexts = words(informal);
export const albumPageDeFormal: AlbumPageTexts = words(formal);
