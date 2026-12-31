<script lang="ts">
  /**
   * Who has access to one object, and the controls to change it. The panel itself loads on first
   * use: it is large, and everything exported from `@stube/ui` is part of the shell's initial
   * load, which has a budget (design D18).
   */
  import type { ComponentProps } from "svelte";
  import Spinner from "./Spinner.svelte";
  import type Body from "./SharePanelBody.svelte";
  import { uiTexts } from "./texts/index.ts";

  const texts = uiTexts();
  const props: ComponentProps<typeof Body> = $props();
  const body = import("./SharePanelBody.svelte");
</script>

<div class="panel">
  {#await body}
    <Spinner label={texts.share.loading} />
  {:then loaded}
    <loaded.default {...props} />
  {:catch}
    <p role="alert">
      {texts.share.missing}
    </p>
  {/await}
</div>

<!--
  The body's rules live here, in the shell's own stylesheet: a window copies the page's stylesheets
  when it mounts, so a stylesheet that only arrives with the lazy body would not reach a window that
  is already open, and an injected <style> is blocked by the shell's policy.
-->
<style>
  .panel :global(.sharing) {
    margin-block-start: var(--space-4);
  }
  .panel :global(.sharing h3) {
    margin: 0 0 var(--space-2);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .panel :global(.sharing ul) {
    list-style: none;
    margin: 0 0 var(--space-3);
    padding: 0;
  }
  /* Who on the first line, the access below, the remove button beside both. */
  .panel :global(.sharing li) {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    column-gap: var(--space-2);
    padding-block: var(--space-1);
  }
  .panel :global(.sharing li > :last-child) {
    grid-column: 2;
    grid-row: 1 / span 2;
  }
  /* The access is a control here, so the remove button is level with it. */
  .panel :global(.sharing li.changes) {
    row-gap: var(--space-1);
  }
  .panel :global(.sharing li.changes > :not(:last-child)) {
    grid-column: 1;
  }
  .panel :global(.sharing li.changes > :last-child) {
    grid-row: 2;
  }
  .panel :global(.sharing li.asking > *) {
    grid-column: 1 / -1;
    grid-row: auto;
  }
  .panel :global(.sharing .asking p) {
    margin: 0;
  }
  .panel :global(.sharing div.asking) {
    margin-block-end: var(--space-3);
  }
  .panel :global(.sharing .answers) {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    padding-block-start: var(--space-2);
  }
  .panel :global(.sharing .who) {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .panel :global(.sharing .meta),
  .panel :global(.sharing .note) {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .panel :global(.sharing .created),
  .panel :global(.sharing .create) {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-3);
  }
</style>
