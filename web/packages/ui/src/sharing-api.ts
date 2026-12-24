/**
 * The sharing calls a module makes outside the share panel. Each one loads `sharing.ts` on first
 * use: everything `@stube/ui` exports is part of the shell's initial load, which has a budget
 * (design D18).
 */
import type * as Sharing from "./sharing.ts";

const sharing = () => import("./sharing.ts");

/** Whether the caller holds a permission on an object. */
export const allowed = async (
  ...args: Parameters<typeof Sharing.allowed>
): ReturnType<typeof Sharing.allowed> => (await sharing()).allowed(...args);
