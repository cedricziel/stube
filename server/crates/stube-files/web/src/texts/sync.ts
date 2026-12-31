import { windowTexts } from "./context.ts";
import { sync, type SyncTexts } from "./sync-en.ts";

/** What the sync of a folder says. Call it while a component starts. */
export const syncTexts = (): SyncTexts => windowTexts()?.sync ?? sync;
