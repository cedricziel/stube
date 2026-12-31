import { trash as du } from "./trash-de.ts";
import type { TrashTexts } from "./trash-en.ts";

/** Restoring from the trash in German with "Sie": only the texts that differ. */
export const trash: TrashTexts = {
  ...du,
  unchecked: (one) =>
    `Es konnte nicht geprüft werden, ob Sie ${one ? "dieses Objekt" : "diese Objekte"} wiederherstellen können.`,
  denied: (total, denied) =>
    denied < total
      ? du.denied(total, denied)
      : `Sie können ${total === 1 ? "dieses Objekt" : "diese Objekte"} nicht wiederherstellen.`,
  why: {
    ...du.why,
    noAnswer: "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
    forbidden: "Ihnen fehlt die Berechtigung dafür.",
  },
};
