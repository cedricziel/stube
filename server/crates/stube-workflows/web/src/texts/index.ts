import { catalogue } from "@stube/ui";
import { en } from "./en.ts";

/** Every text of Workflows in one language. */
export type Texts = typeof en;

export const { texts, load: loadTexts } = catalogue<Texts>(
  en,
  () => import("./de.ts").then((m) => m.de),
  () => import("./de-formal.ts").then((m) => m.deFormal),
);
