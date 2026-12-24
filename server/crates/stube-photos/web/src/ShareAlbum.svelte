<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel } from "@stube/ui";
  import { ALBUM_ROLES_SHARED, NOT_SHOWN_WHY, notShownLabel } from "./albums.ts";

  /** "Share" for an album of the member's own: who may look at it, and what they will not see. */
  let {
    ctx,
    id,
    title,
    notShown,
    onopen,
  }: {
    ctx: ModuleContext;
    /** The global album id. */
    id: string;
    title: string;
    /** How many of the album's photos others do not see, as the album was last read. */
    notShown: number | null | undefined;
    /** Called before the dialog opens, so the count is read afresh; its answer is not waited for. */
    onopen?: () => void;
  } = $props();

  let open = $state(false);
  const count = $derived(notShownLabel(notShown));
  const formats = {
    date: (iso: string): string =>
      new Intl.DateTimeFormat(ctx.session.locale, {
        dateStyle: "medium",
        timeZone: ctx.session.timeZone,
      }).format(new Date(iso)),
  };
</script>

<Button
  onclick={() => {
    onopen?.();
    open = true;
  }}>Share</Button
>

<Dialog bind:open title={`Share “${title}”`} description="People you share it with can look at its photos and videos. They cannot change it.">
  {#if open}
    {#key id}
      <SharePanel {ctx} object={id} {formats} roles={ALBUM_ROLES_SHARED} links={false} everyone />
    {/key}
    <div class="notes" aria-live="polite">
      {#if count}
        <p class="count">{count}</p>
        <p class="why">{NOT_SHOWN_WHY}</p>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    <Button
      variant="primary"
      onclick={() => {
        open = false;
      }}>Done</Button
    >
  {/snippet}
</Dialog>

<style>
  .notes {
    margin-block-start: var(--space-3);
  }
  p {
    margin: 0;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .count {
    color: var(--ink);
  }
  .why {
    color: var(--ink-muted);
  }
</style>
