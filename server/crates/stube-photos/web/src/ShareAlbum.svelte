<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel } from "@stube/ui";
  import { LOOKING, LOOKING_AND_ADDING, notShownLabel } from "./albums.ts";

  /** "Share" for an album of the member's own: who may look at it, and what they will not see. */
  let {
    ctx,
    id,
    title,
    notShown,
    adding,
    onopen,
    onchange,
  }: {
    ctx: ModuleContext;
    /** The global album id. */
    id: string;
    title: string;
    /** How many of the album's photos others do not see, as the album was last read. */
    notShown: number | null | undefined;
    /** Whether people can be let add photos of their own: the server offers it. */
    adding: boolean;
    /** Called before the dialog opens, so the count is read afresh; its answer is not waited for. */
    onopen?: () => void;
    /** Called after the album was shared or a share removed, so the count is read afresh. */
    onchange?: () => void;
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

<Dialog bind:open title={`Share “${title}”`} description={adding
    ? "People you share with can look at the photos and videos. With “Can view and add” they can also add their own and take those out again."
    : "People you share with can look at the photos and videos. They cannot add, change or remove any."}>
  {#if open}
    {#key id}
      <SharePanel {ctx} object={id} {formats} roles={adding ? LOOKING_AND_ADDING : LOOKING} links={false} everyone changeRoles heading={false} {onchange} />
    {/key}
    <div aria-live="polite">
      {#if count}<p class="count">{count}</p>{/if}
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
  .count {
    margin: var(--space-3) 0 0;
    color: var(--ink);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
