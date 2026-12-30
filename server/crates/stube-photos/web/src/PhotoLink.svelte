<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel } from "@stube/ui";

  /** "Share link" for one photo: what the link gives, then the object's links. */
  let {
    open = $bindable(false),
    ctx,
    id,
    motion,
  }: {
    open?: boolean;
    ctx: ModuleContext;
    /** The global asset id. */
    id: string;
    /** A Live Photo: the link shows its still alone. */
    motion: boolean;
  } = $props();

  const formats = {
    date: (iso: string): string =>
      new Intl.DateTimeFormat(ctx.session.locale, {
        dateStyle: "medium",
        timeZone: ctx.session.timeZone,
      }).format(new Date(iso)),
  };
</script>

<Dialog bind:open title="Share link">
  {#if open}
    <p>People with the link see and can download a smaller copy, without location or camera data.</p>
    {#if motion}<p>The motion is not included.</p>{/if}
    {#key id}
      <SharePanel {ctx} object={id} {formats} people={false} password heading={false} />
    {/key}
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
  p {
    margin: 0 0 var(--space-2);
  }
</style>
