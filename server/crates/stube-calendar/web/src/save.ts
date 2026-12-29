import type { ModuleContext } from "@stube/sdk";
import { request, type Calendar } from "./api.ts";
import { local } from "./client.ts";

const exportOf = (id: string) =>
  // eslint-disable-next-line stube/generated-client -- the browser downloads a file from here
  `/api/calendar/v1/calendars/${local(id)}/export`;

/**
 * Saves a whole calendar as one .ics file. Hub gets the ID and shows its own dialog. A browser
 * streams the file to disk itself and would show a refusal only as a failed download, so ask
 * first and drop the answer at its headers.
 */
export async function save(ctx: ModuleContext, { id, kind, name }: Calendar) {
  try {
    if (ctx.objects.save) {
      const { saved } = await ctx.objects.save(id);
      if (saved && !ctx.signal.aborted)
        ctx.toast(`${name} saved.`, { kind: "success" });
      return;
    }
    const path = exportOf(id);
    await (await request(ctx, path)).body?.cancel();
    if (ctx.signal.aborted) return;
    const link = document.createElement("a");
    link.href = ctx.api.mediaUrl(path);
    link.download = name + (kind === "added" ? "" : " calendar") + ".ics";
    link.rel = "noopener";
    link.click();
  } catch (error) {
    if (ctx.signal.aborted) return;
    // A Hub from before this feature knows files only.
    const old = (error as { code?: unknown }).code === "unsupported";
    ctx.toast(
      old
        ? "This version of Hub cannot save a calendar. Update Hub, or open Stube in a browser."
        : `${name} could not be saved. Try again.`,
      { kind: "error" },
    );
  }
}
