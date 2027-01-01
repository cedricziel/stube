import type { ApiAccess, ModuleContext } from "@stube/sdk";
import { saveBlob, clipName, filenameFrom } from "./save.ts";
import {
  localId,
  motionPath,
  originalPath,
  throwProblem,
  type TimelineAsset,
} from "./timeline.ts";

/** Whether Photos offers Download here: not in a link session, and not in the Hub's web view. */
export function offersDownload(
  ctx: Pick<ModuleContext, "session" | "objects">,
): boolean {
  // The Hub's web view is the host that has `objects.save`. It cancels the link navigation that
  // starts a download (`ModuleWebViewNavigation` follows only the host's own page), so there the
  // button would do nothing.
  return ctx.session.kind !== "link" && ctx.objects.save === undefined;
}

/**
 * One photo as its own file, and for a Live Photo its clip after it, as the viewer does. A clip
 * that is gone or that the member may not get never keeps the still from being saved; any other
 * failure saves nothing.
 */
export async function saveOriginal(
  api: ApiAccess,
  asset: TimelineAsset,
  signal: AbortSignal,
): Promise<boolean> {
  const response = await api.fetch(originalPath(asset), { signal });
  if (!response.ok)
    return await throwProblem(response, "The original could not be downloaded");
  const blob = await response.blob();
  const name = filenameFrom(
    response.headers.get("content-disposition"),
    localId(asset.id),
  );
  let clip: { blob: Blob; name: string } | undefined;
  let clipGone = false;
  if (asset.kind === "photo" && asset.has_motion === true) {
    const motion = await api.fetch(motionPath(asset), { signal });
    if (motion.status === 404 || motion.status === 403) clipGone = true;
    else if (!motion.ok)
      return await throwProblem(
        motion,
        "The motion clip could not be downloaded",
      );
    else
      clip = {
        blob: await motion.blob(),
        name: clipName(name, motion.headers.get("content-type")),
      };
  }
  if (signal.aborted) return false;
  saveBlob(blob, name);
  if (clip) saveBlob(clip.blob, clip.name);
  return clipGone;
}
