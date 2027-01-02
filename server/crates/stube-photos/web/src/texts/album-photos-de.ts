/** The photos of an open album in German, in the words of the phone app: "du", then where "Sie" differs. */
import type { AlbumPhotosTexts } from "./album-photos-en.ts";

const photos = (count: number): string =>
  `${String(count)} ${count === 1 ? "Foto" : "Fotos"}`;

function words(polite: boolean): AlbumPhotosTexts {
  const say = (informal: string, formal: string): string =>
    polite ? formal : informal;
  const again = say(
    "Versuche es noch einmal.",
    "Versuchen Sie es noch einmal.",
  );
  const can = say("Du kannst", "Sie können");
  const own = say("deine", "Ihre");
  const gone = "Dieses Album ist nicht mehr verfügbar";
  return {
    loading: "Inhalt des Albums wird geladen",
    grid: "Fotos in diesem Album",
    arrange: "Fotos anordnen",
    all: "Alle",
    days: "Tage",
    none: "Keine Fotos in diesem Album",
    loadFailed: "Die Fotos konnten nicht geladen werden",
    moreFailed: "Weitere Fotos konnten nicht geladen werden",
    moreFailedSaid: "Weitere Fotos konnten nicht geladen werden",
    restarted: "Das Album wird von vorn angezeigt.",
    onlyOwn: {
      addOrRemove: `${can} nur ${own} eigenen Fotos hinzufügen oder entfernen.`,
      remove: `${can} nur ${own} eigenen Fotos entfernen.`,
      add: `${can} nur ${own} eigenen Fotos hinzufügen.`,
    },
    onlyAdded: `${can} nur Fotos entfernen, die ${say("du hinzugefügt hast", "Sie hinzugefügt haben")}`,
    removing: "Diese Fotos werden schon entfernt",
    coverSet: "Cover geändert",
    coverConflict: `Das Album wurde inzwischen woanders geändert. ${say("Wähle", "Wählen Sie")} das Cover noch einmal.`,
    coverGone: gone,
    coverRefused: "Dieses Foto kann nicht als Cover verwendet werden",
    coverFailed: `Das Cover konnte nicht geändert werden. ${again}`,
    removed: `Aus dem Album entfernt. Das Foto bleibt in ${say("deiner", "Ihrer")} Mediathek.`,
    removedOfOthers:
      "Aus dem Album entfernt. Das Foto bleibt in der Mediathek der Person, die es hinzugefügt hat.",
    notInAlbum: "Dieses Foto ist nicht mehr in diesem Album verfügbar.",
    removeFailed: "Das Foto konnte nicht aus dem Album entfernt werden",
    albumGone: gone,
    summary: {
      removed: (count) => `${photos(count)} aus dem Album entfernt.`,
      missing: (count) =>
        `${photos(count)} ${count === 1 ? "war" : "waren"} nicht mehr darin.`,
      leftOut: (count) =>
        count === 1
          ? "1 Foto wird schon entfernt und wurde ausgelassen."
          : `${photos(count)} werden schon entfernt und wurden ausgelassen.`,
      kept: (count, mine) =>
        !mine
          ? "Wer ein Foto hinzugefügt hat, behält es."
          : count === 1
            ? `Das Foto bleibt in ${say("deiner", "Ihrer")} Mediathek.`
            : `Die Fotos bleiben in ${say("deiner", "Ihrer")} Mediathek.`,
      nothing: "Es wurden keine Fotos aus dem Album entfernt.",
    },
  };
}

export const albumPhotosDe: AlbumPhotosTexts = words(false);
export const albumPhotosDeFormal: AlbumPhotosTexts = words(true);
