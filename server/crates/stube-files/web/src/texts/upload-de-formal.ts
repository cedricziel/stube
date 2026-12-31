import { upload as du } from "./upload-de.ts";
import type { UploadTexts } from "./upload-en.ts";

/** What the queue of uploads says in German with "Sie": only the texts that differ. */
export const upload: UploadTexts = {
  ...du,
  name: (name, why) =>
    `Der Server nimmt den Namen „${name}“ nicht an. Er meldet: „${why}“. Benennen Sie die Datei um und fügen Sie sie noch einmal hinzu.`,
  folderName: (name, why) =>
    `Der Server nimmt den Ordnernamen „${name}“ nicht an. Er meldet: „${why}“. Benennen Sie den Ordner um und fügen Sie ihn noch einmal hinzu.`,
  expired:
    "Die geteilte Datei ist abgelaufen. Teilen Sie sie noch einmal mit der App „Dateien“.",
  gone: "Die geteilte Datei ist nicht mehr verfügbar. Teilen Sie sie noch einmal mit der App „Dateien“.",
  noSpace: ({ extensions }) => {
    switch (extensions["scope"]) {
      case "account":
        return "Ihr Speicherplatz ist voll. Löschen Sie Dateien endgültig oder bitten Sie einen Admin des Haushalts um mehr Platz.";
      case "household":
        return "Der Speicherplatz dieses Haushalts ist voll. Bitten Sie einen Admin des Haushalts um mehr Platz.";
      case "instance":
        return "Auf dem Server ist kein Platz mehr. Bitten Sie die Person, die ihn betreibt, Platz zu schaffen.";
      default:
        return "Dafür ist kein Platz mehr. Bitten Sie einen Admin des Haushalts um mehr Platz.";
    }
  },
};
