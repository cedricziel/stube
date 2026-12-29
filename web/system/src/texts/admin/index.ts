import { catalogue } from "../catalogue.ts";
import { en } from "./en.ts";

/** Every text of Admin in one language. */
export type AdminTexts = typeof en;

/** Apart from the texts of Settings, so that opening one app does not load the other's. */
export const { texts: adminTexts, load: loadAdminTexts } =
  catalogue<AdminTexts>(
    en,
    () => import("./de.ts").then((m) => m.de),
    () => import("./de-formal.ts").then((m) => m.deFormal),
  );
