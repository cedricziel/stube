<script lang="ts">
  import { Button, TextField } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onDestroy } from "svelte";
  import type { FileNode } from "./api.ts";
  import { canonicalLink } from "./link.ts";

  let {
    ctx,
    node,
    label,
  }: {
    ctx: ModuleContext;
    /** The item the link names; the section is made anew for each item. */
    node: FileNode;
    /** The item's name, or its space's. */
    label: string;
  } = $props();

  /** What the member last asked for: nothing, a copy, or a link to select by hand. */
  let result = $state<"none" | "copied" | "manual">("none");
  let alive = true;
  onDestroy(() => {
    alive = false;
  });

  async function copy(): Promise<void> {
    const url = canonicalLink(ctx.api, ctx.basePath, node);
    let next: "copied" | "manual" = "copied";
    try {
      await navigator.clipboard.writeText(url);
    } catch {
      next = "manual";
    }
    // Another item was selected meanwhile: its panel is a new one and shows nothing of this.
    if (alive) result = next;
  }

  const select = (event: FocusEvent): void => {
    (event.currentTarget as HTMLInputElement).select();
  };
</script>

<section class="link" aria-label="Link">
  <h3>Link</h3>
  <p class="note">
    Opens this {node.kind} for people who are signed in and can already see it.
    Copying it does not share it or give anyone access.
  </p>
  <Button variant="secondary" onclick={() => void copy()}>Copy link</Button>
  <p class="note" role="status">
    {result === "copied"
      ? "Link copied."
      : result === "manual"
        ? "The link could not be copied. Select it and copy it yourself."
        : ""}
  </p>
  {#if result === "manual"}
    <TextField
      label={`Link to ${label}`}
      value={canonicalLink(ctx.api, ctx.basePath, node)}
      readonly
      onfocus={select}
    />
  {/if}
</section>

<style>
  .link {
    display: grid;
    justify-items: start;
    gap: var(--space-2);
    margin-block-start: var(--space-4);
  }
  .link > :global(*) {
    max-inline-size: 100%;
  }
  h3 {
    margin: 0;
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .note {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .note:empty {
    display: none;
  }
</style>
