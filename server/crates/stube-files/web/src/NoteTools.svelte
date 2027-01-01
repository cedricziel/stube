<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel } from "@stube/ui";
  import { onMount } from "svelte";
  import { allowed, type FileNode } from "./api.ts";
  import type { Formats } from "./format.ts";
  import { viewerTexts } from "./texts/viewer.ts";

  let {
    ctx,
    node,
    formats,
    mayEdit = $bindable(),
  }: {
    ctx: ModuleContext;
    node: FileNode;
    formats: Formats;
    /** Whether the person may write in the note. */
    mayEdit: boolean;
  } = $props();

  const t = viewerTexts();

  /** What the person may do; a question that failed offers nothing. */
  let may = $state({ edit: false, share: false });
  onMount(() => {
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    for (const right of ["edit", "share"] as const)
      allowed(ctx.api, right, node.id, signal).then(
        (yes) => {
          if (!signal.aborted) may[right] = yes;
        },
        () => undefined,
      );
    return () => {
      leave.abort();
    };
  });

  let sharing = $state(false);
  $effect(() => {
    mayEdit =
      may.edit &&
      node.origin === "managed" &&
      /\.(md|markdown)$/i.test(node.name);
  });
</script>

{#if may.share}
  <Button
    variant="quiet"
    onclick={() => {
      sharing = true;
    }}
  >
    {t.share}
  </Button>
{/if}
<Dialog bind:open={sharing} title={t.shareNamed(node.name)}>
  {#if sharing}
    <SharePanel changeRoles="members" {ctx} object={node.id} {formats} />
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        sharing = false;
      }}
    >
      {t.shareClose}
    </Button>
  {/snippet}
</Dialog>
