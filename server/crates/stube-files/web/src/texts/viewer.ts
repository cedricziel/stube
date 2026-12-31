import { windowTexts } from "./context.ts";
import { viewer, type ViewerTexts } from "./viewer-en.ts";

/** What a file says that is shown on its own. Call it while a component starts. */
export const viewerTexts = (): ViewerTexts => windowTexts()?.viewer ?? viewer;
