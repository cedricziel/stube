import type { ModuleContext } from "@stube/sdk";
import { getContext } from "svelte";
import { canUseAlbums } from "./albums.ts";

/** Under which the module hands its context to the viewers, for "Share link". */
export const LINK_SHARE = Symbol("photos:link-share");

/** The module's context when this session is a member's; a link or a guest shares nothing. */
export function linkSharing(): ModuleContext | undefined {
  const ctx = getContext<ModuleContext | undefined>(LINK_SHARE);
  return ctx && canUseAlbums(ctx.session) ? ctx : undefined;
}
