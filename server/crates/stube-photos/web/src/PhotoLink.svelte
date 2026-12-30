<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel, Spinner } from "@stube/ui";
  import { fetchAsset } from "./asset.ts";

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

  /** A link shows the preview, so there is none to make before it exists. */
  let preview = $state<{ id: string; state: string } | null>(null);
  $effect(() => {
    if (!open) return;
    const asked = id;
    const gone = new AbortController();
    preview = null;
    void fetchAsset(ctx.api, { id: asked }, gone.signal).then(
      (details) => {
        preview = { id: asked, state: details.state };
      },
      (error: unknown) => {
        if (gone.signal.aborted) return;
        console.error(error);
        preview = { id: asked, state: "unknown" };
      },
    );
    return () => {
      gone.abort();
    };
  });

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
    {#if preview?.id !== id}
      <Spinner label="Checking the photo" />
    {:else if preview.state === "ready"}
      <p>People with the link see and can download a smaller copy, without location or camera data.</p>
      {#if motion}<p>The motion is not included.</p>{/if}
      {#key id}
        <SharePanel {ctx} object={id} {formats} people={false} password heading={false} />
      {/key}
    {:else if preview.state === "pending"}
      <p>A link can be made once the preview of this photo is ready.</p>
    {:else if preview.state === "failed"}
      <p>This photo can't be shown, so it can't be shared by link.</p>
    {:else}
      <p role="alert">The photo could not be checked. Close this and try again.</p>
    {/if}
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
