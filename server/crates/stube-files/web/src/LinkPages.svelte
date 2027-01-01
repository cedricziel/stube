<script lang="ts">
  import { type ModuleContext, fillRoute } from "@stube/sdk";
  import type { Left } from "./link-rows.ts";
  import LinkSteps from "./LinkSteps.svelte";
  import LinkView from "./LinkView.svelte";
  import type FileViewer from "./Viewer.svelte";

  /** What a visitor sees of a shared folder: a list, or one of its files with the way to the others. */
  let {
    ctx,
    root,
    folder,
    file,
    came,
    Viewer,
  }: {
    ctx: ModuleContext;
    /** The linked folder. */
    root: string;
    /** The folder shown, or the one that `file` was opened from. */
    folder: string;
    file: string | undefined;
    /** What the window showed before. */
    came: string | undefined;
    /** Handed in, because an import from here would take it out of the start of Files. */
    Viewer: typeof FileViewer;
  } = $props();

  /** The list the file was opened from. */
  let left = $state.raw<Left>();
</script>

{#if file}
  <div class="one-of-many">
    <Viewer {ctx} id={file} back={fillRoute("/folder/{id}", { id: folder })} />
    {#key folder}
      <LinkSteps {ctx} {folder} id={file} {left} />
    {/key}
  </div>
{:else}
  <LinkView
    {ctx}
    {root}
    id={folder}
    {came}
    {left}
    onleave={(list: Left) => {
      left = list;
    }}
  />
{/if}

<style>
  .one-of-many {
    display: grid;
    grid-template: minmax(0, 1fr) auto / minmax(0, 1fr);
    block-size: 100%;
  }
</style>
