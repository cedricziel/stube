import { sync as du } from "./sync-de.ts";
import type { SyncTexts } from "./sync-en.ts";

/** Which Macs keep a folder in sync, in German with "Sie": only the texts that differ. */
export const sync: SyncTexts = {
  ...du,
  stop: {
    ...du.stop,
    refused: (mac) =>
      `Der Server hat die Anfrage an „${mac}“ abgelehnt. Prüfen Sie den Stand, bevor Sie es noch einmal versuchen.`,
    unsure: (mac) =>
      `Es ist nicht sicher, ob die Anfrage an „${mac}“ angekommen ist. Prüfen Sie den Stand, bevor Sie es noch einmal versuchen.`,
  },
};
