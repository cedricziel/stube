import { windowTexts } from "./context.ts";
import { exporting, type ExportTexts } from "./export-en.ts";

/** What copying a folder says. Call it while a component starts. */
export const exportTexts = (): ExportTexts =>
  windowTexts()?.exporting ?? exporting;
