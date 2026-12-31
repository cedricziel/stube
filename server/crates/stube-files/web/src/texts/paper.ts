import { windowTexts } from "./context.ts";
import { paper, type PaperTexts } from "./paper-en.ts";

/** What a PDF and an office document say. Call it while a component starts. */
export const paperTexts = (): PaperTexts => windowTexts()?.paper ?? paper;
