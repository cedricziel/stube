<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { type FileNode, folderArchive, folderArchiveUrl } from "./api.ts";
  import { frameTexts } from "./texts/frame.ts";

  let {
    ctx,
    folder,
    label,
    action,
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

  const { download: t } = frameTexts();
  const REASONS: Readonly<Record<string, string>> = {
    "urn:stube:problem:unauthenticated":
      t.signedOut,
    "urn:stube:problem:not-found": t.gone,
    "urn:stube:problem:forbidden": t.gone,
    "urn:stube:problem:rate-limited": t.busy,
  };

  function failure(name: string, error: unknown): string {
    const said = t.failed(name);
    if (!(error instanceof ProblemError)) return said;
    const reason = REASONS[error.type] ?? t.other(error.title);
    return `${said} ${reason}`;
  }

  /**
   * The browser streams the ZIP to disk itself, so the page holds none of it. A refusal would only
   * show as a failed download there, so ask first and drop the answer at its headers.
   */
  async function hand(name: string): Promise<void> {
    const response = await folderArchive(ctx.api, folder.id, ctx.signal);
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
          ctx.toast(
            // A link's host only starts the download.
            ctx.session.kind === "link"
              ? t.startedFolder
              : t.saved,
            { kind: "success" },
          );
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

{#if !ctx.objects.save || (["user", "link"].includes(ctx.session.kind) && ctx.objects.folderArchives)}
  <Button loading={downloading} onclick={() => void download()}>
    {action ?? t.folder}
  </Button>
{/if}
