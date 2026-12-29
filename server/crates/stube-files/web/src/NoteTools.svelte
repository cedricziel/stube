<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel } from "@stube/ui";
  import { onMount } from "svelte";
  import { allowed, type FileNode } from "./api.ts";
  import type { Formats } from "./format.ts";
  import type { Leaving, MayLeave } from "./leave.ts";

  let {
    ctx,
    node,
    formats,
    onsaved,
    before,
    mayTick = $bindable(),
  }: {
    ctx: ModuleContext;
    node: FileNode;
    formats: Formats;
    onsaved: () => void;
    /** Ends what the page still saves, so that the editor starts from it. */
    before: () => Promise<void>;
    /** Whether the person may tick checkboxes: not while an older text waits to be saved. */
    mayTick: boolean;
  } = $props();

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

  let editing = $state(false);
  /** Kept while the editor is closed with unsaved text. */
  let draft = $state(false);
  let editor = $state.raw<Leaving | null>();
  export function mayLeave(): MayLeave {
    return editor?.mayLeave() ?? true;
  }
  let sharing = $state(false);
  const mayEdit = $derived(
    may.edit && node.origin === "managed" && /\.(md|markdown)$/i.test(node.name),
  );
  $effect(() => {
    mayTick = mayEdit && !draft;
  });
</script>

{#if mayEdit}
  <Button
    variant="quiet"
    onclick={async () => {
      await before();
      draft = editing = true;
    }}
  >
    {draft && !editing ? "Resume note" : "Edit note"}
  </Button>
{/if}
{#if may.share}
  <Button
    variant="quiet"
    onclick={() => {
      sharing = true;
    }}
  >
    Share
  </Button>
{/if}
{#if draft}
  {#await import("./NoteEditor.svelte") then { default: NoteEditor }}
    <NoteEditor
      bind:this={editor}
      {ctx}
      bind:open={editing}
      source={node}
      parent={node.parent ?? null}
      label="the note's folder"
      {onsaved}
      discard={() => {
        draft = false;
      }}
    />
  {:catch}
    <p role="alert">The editor could not be loaded. Reload the page to try again.</p>
  {/await}
{/if}
<Dialog bind:open={sharing} title={`Share ${node.name}`}>
  {#if sharing}
    <SharePanel changeRoles="members" {ctx} object={node.id} {formats} />
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        sharing = false;
      }}
    >
      Close
    </Button>
  {/snippet}
</Dialog>
