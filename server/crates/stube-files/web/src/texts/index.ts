import { catalogue } from "@stube/ui";
import type { WindowTexts } from "./context.ts";

/** The texts of the window of Notes; null in English, which each part has itself. */
export const { texts: loadedTexts, load: loadTexts } =
  catalogue<WindowTexts | null>(
    null,
    () => import("./de.ts").then((m) => m.texts),
    () => import("./de-formal.ts").then((m) => m.texts),
  );
