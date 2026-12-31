import { dialogs as du } from "./dialogs-de.ts";
import type { DialogTexts } from "./dialogs-en.ts";

/** The dialogs for a name and for a folder in German with "Sie": only the texts that differ. */
export const dialogs: DialogTexts = {
  ...du,
  enterName: "Geben Sie einen Namen ein.",
  noAnswer: "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
};
