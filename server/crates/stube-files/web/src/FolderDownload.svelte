<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { type FileNode, folderArchive } from "./api.ts";
  import { saveBlob } from "./save.ts";

  let {
    ctx,
    folder,
    label,
    action = "Download folder",
  }: {
    ctx: ModuleContext;
    folder: FileNode;
    label: string;
    action?: string;
  } = $props();
  let downloading = $state(false);

  async function download(): Promise<void> {
    const name = label;
    downloading = true;
    try {
      if (ctx.objects.save) {
        const { saved } = await ctx.objects.save(folder.id);
        if (saved && !ctx.signal.aborted)
          ctx.toast(`Saved ${name}.zip.`, { kind: "success" });
        return;
      }
      const response = await folderArchive(ctx.api, folder.id, ctx.signal);
      const blob = await response.blob();
      if (!ctx.signal.aborted) saveBlob(blob, `${name}.zip`);
    } catch {
      if (ctx.signal.aborted) return;
      ctx.toast(`${name} could not be downloaded.`, { kind: "error" });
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
