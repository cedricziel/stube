import type { UploadTexts } from "./upload-en.ts";

const files = (count: number): string =>
  count === 1 ? "1 Datei" : `${String(count)} Dateien`;

/** What the queue of uploads says in German with "du"; `upload-de-formal.ts` has what differs. */
export const upload: UploadTexts = {
  failed: "Das Hochladen hat nicht geklappt.",
  name: (name, why) =>
    `Der Server nimmt den Namen „${name}“ nicht an. Er meldet: „${why}“. Benenne die Datei um und füge sie noch einmal hinzu.`,
  folderName: (name, why) =>
    `Der Server nimmt den Ordnernamen „${name}“ nicht an. Er meldet: „${why}“. Benenne den Ordner um und füge ihn noch einmal hinzu.`,
  tooLarge: "Die Datei ist größer, als dieser Server erlaubt.",
  expired:
    "Die geteilte Datei ist abgelaufen. Teile sie noch einmal mit der App „Dateien“.",
  gone: "Die geteilte Datei ist nicht mehr verfügbar. Teile sie noch einmal mit der App „Dateien“.",
  noSpace: ({ extensions }) => {
    switch (extensions["scope"]) {
      case "account":
        return "Dein Speicherplatz ist voll. Lösche Dateien endgültig oder bitte einen Admin des Haushalts um mehr Platz.";
      case "household":
        return "Der Speicherplatz dieses Haushalts ist voll. Bitte einen Admin des Haushalts um mehr Platz.";
      case "instance":
        return "Auf dem Server ist kein Platz mehr. Bitte die Person, die ihn betreibt, Platz zu schaffen.";
      default:
        return "Dafür ist kein Platz mehr. Bitte einen Admin des Haushalts um mehr Platz.";
    }
  },
  other: (title) => `Der Server meldet: „${title}“`,
  paused: "Das Hochladen ist angehalten",
  pausedFor: (why) => `Das Hochladen ist angehalten: ${why}`,
  uploading: (count) =>
    `${files(count)} ${count === 1 ? "wird" : "werden"} hochgeladen`,
  outcome: (added, there) => {
    const were = there === 1 ? "war" : "waren";
    return added > 0
      ? `${files(added)} hinzugefügt, ${String(there)} ${were} schon hier.`
      : `${files(there)} ${were} schon hier.`;
  },
};
