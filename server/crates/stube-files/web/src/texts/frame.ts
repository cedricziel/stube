import { windowTexts } from "./context.ts";
import { frame, type FrameTexts } from "./frame-en.ts";

/** What the window of Files says around its lists. Call it while a component starts. */
export const frameTexts = (): FrameTexts => windowTexts()?.frame ?? frame;
