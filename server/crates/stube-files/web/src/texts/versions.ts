import { windowTexts } from "./context.ts";
import { type VersionsTexts, versions } from "./versions-en.ts";

/** What the versions of a file say. Call it while a component starts. */
export const versionsTexts = (): VersionsTexts =>
  windowTexts()?.versions ?? versions;
