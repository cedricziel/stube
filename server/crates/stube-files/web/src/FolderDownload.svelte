<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { type FileNode, folderArchive, folderArchiveUrl } from "./api.ts";
  import { saveBlob } from "./save.ts";

  let {
    ctx,
    folder,
    label,
    action = "Download folder",
    onpress,
  }: {
    ctx: ModuleContext;
    folder: FileNode;
    label: string;
    action?: string;
    /** Runs as a download starts. */
    onpress?: (() => void) | undefined;
  } = $props();
  let downloading = $state(false);

  const GONE = "It was removed, or you no longer have access to it.";
  const REASONS: Readonly<Record<string, string>> = {
    "urn:stube:problem:unauthenticated":
      "You are signed out. Sign in again to download it.",
    "urn:stube:problem:not-found": GONE,
    "urn:stube:problem:forbidden": GONE,
    "urn:stube:problem:rate-limited": "Too many requests. Try again in a moment.",
  };

  function failure(name: string, error: unknown): string {
    const said = `${name} could not be downloaded.`;
    if (!(error instanceof ProblemError)) return said;
    const reason = REASONS[error.type] ?? error.title;
    return `${said} ${reason}`;
  }

  /**
   * The browser streams the ZIP to disk itself, so the page holds none of it. A refusal would only
   * show as a failed download there, so ask first and drop the answer at its headers.
   *
   * A link window is the exception: it signs `api.fetch` with a bearer token that a browser's own
   * download does not send (client-architecture D27), so it reads the ZIP itself.
   */
  async function hand(name: string): Promise<void> {
    const response = await folderArchive(ctx.api, folder.id, ctx.signal);
    if (ctx.session.kind === "link") {
      const blob = await response.blob();
      if (!ctx.signal.aborted) saveBlob(blob, `${name}.zip`);
      return;
    }
    await response.body?.cancel();
    if (ctx.signal.aborted) return;
    const link = document.createElement("a");
    link.href = folderArchiveUrl(ctx.api, folder.id);
    link.download = `${name}.zip`;
    link.rel = "noopener";
    link.click();
  }

  async function download(): Promise<void> {
    const name = label;
    downloading = true;
    onpress?.();
    try {
      if (ctx.objects.save) {
        const { saved } = await ctx.objects.save(folder.id);
        if (saved && !ctx.signal.aborted)
          ctx.toast("ZIP saved.", { kind: "success" });
        return;
      }
      await hand(name);
    } catch (error) {
      if (ctx.signal.aborted) return;
      ctx.toast(failure(name, error), { kind: "error" });
    } finally {
      downloading = false;
    }
  }
</script>

{#if !ctx.objects.save || (ctx.session.kind === "user" && ctx.objects.folderArchives)}
  <Button loading={downloading} onclick={() => void download()}>
    {action}
  </Button>
{/if}
