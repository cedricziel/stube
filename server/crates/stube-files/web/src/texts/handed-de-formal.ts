import { handed as du } from "./handed-de.ts";
import type { HandedTexts } from "./handed-en.ts";

/** Shared links and saving shared files in German with "Sie": only the texts that differ. */
export const handed: HandedTexts = {
  ...du,
  save: {
    ...du.save,
    again: (count, why) =>
      du.save.again(count, why).replace("Teile sie", "Teilen Sie sie"),
    nothingAbout:
      "Teilen Sie Dateien aus einer anderen App mit der App „Dateien“, um sie hier zu speichern.",
    choose: "Wählen Sie einen Ordner zum Speichern.",
  },
};
