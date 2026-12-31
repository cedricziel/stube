import { windowTexts } from "./context.ts";
import { mounts, type MountsTexts } from "./mounts-en.ts";

/** What folders on the server's disks say. Call it while a component starts. */
export const mountsTexts = (): MountsTexts => windowTexts()?.mounts ?? mounts;
