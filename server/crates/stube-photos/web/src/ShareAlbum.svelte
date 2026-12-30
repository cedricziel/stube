<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import type { AccessKept } from "@stube/ui";
  import { Button, Dialog, SharePanel } from "@stube/ui";
  import { photosTexts } from "./texts/index.ts";
  import { LOOKING, LOOKING_AND_ADDING, notShownLabel } from "./albums.ts";

  /** "Share" for an album of the member's own: who may look at it, and what they will not see. */
  const labels = photosTexts().albumActions;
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
    /**
     * Called after the album was shared or a share removed, so the count is read afresh. That can be
     * after the screen moved on: `sharedId` is the album the dialog was opened for.
     */
    onchange?: (sharedId: string) => void;
  } = $props();

  let open = $state(false);
  export function show(): void {
    onopen?.();
    openedFor = id;
    open = true;
  }
  /** Not a prop read when the share finishes: by then `id` can be another album's. */
  let openedFor = "";
  const count = $derived(notShownLabel(notShown));
  const formats = {
    date: (iso: string): string =>
      new Intl.DateTimeFormat(ctx.session.locale, {
        dateStyle: "medium",
        timeZone: ctx.session.timeZone,
      }).format(new Date(iso)),
  };

  /** What stopping one share asks: it says who keeps the album, so it claims no more than happens. */
  function question(who: string, kept: AccessKept): string {
    if (kept.throughEveryone) {
      const adding = kept.losesAdding ? " They can no longer add to it." : "";
      return `Stop sharing with ${who}? They can still see the album through “Everyone in the household”.${adding}`;
    }
    if (kept.household && kept.named)
      return "Stop sharing with everyone in the household? People you chose by name keep the album. The others lose it, and what they added is no longer shown.";
    return `Stop sharing with ${who}? They lose the album, and the others no longer see what they added.`;
  }
</script>

<Button onclick={show}>{labels.share}</Button>

<Dialog bind:open title={`Share “${title}”`} description={adding
    ? "People you share with can look at the photos and videos. With “Can view and add” they can also add their own and take those out again."
    : "People you share with can look at the photos and videos. They cannot add, change or remove any."}>
  {#if open}
    {#key id}
      <SharePanel {ctx} object={id} {formats} roles={adding ? LOOKING_AND_ADDING : LOOKING} links={false} everyone changeRoles heading={false} confirmRemove={question} onchange={() => onchange?.(openedFor)} />
    {/key}
    <p class="backup">If a phone’s backup fills this album, new photos are added and shared too, with their location.</p>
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
  .backup {
    margin: var(--space-3) 0 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .count {
    margin: var(--space-3) 0 0;
    color: var(--ink);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
