<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import type { AccessKept } from "@stube/ui";
  import { Button, Dialog, SharePanel } from "@stube/ui";
  import { photosTexts } from "./texts/index.ts";
  import { notShownLabel, shareRoles } from "./album-page-text.ts";
  import { albumPageTexts } from "./texts/album-en.ts";

  /** "Share" for an album of the member's own: who may look at it, and what they will not see. */
  const labels = photosTexts().albumActions;
  const texts = albumPageTexts();
  let {
    ctx,
    id,
    title,
    notShown,
    adding,
    short = false,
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
    /** There is room only for a short word on the button. */
    short?: boolean;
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
  const count = $derived(notShownLabel(notShown, texts));
  const formats = {
    date: (iso: string): string =>
      new Intl.DateTimeFormat(ctx.session.locale, {
        dateStyle: "medium",
        timeZone: ctx.session.timeZone,
      }).format(new Date(iso)),
  };

  /** What stopping one share asks: it says who keeps the album, so it claims no more than happens. */
  function question(who: string, kept: AccessKept): string {
    if (kept.throughEveryone)
      return texts.share.stopThroughEveryone(who, kept.losesAdding);
    if (kept.household && kept.named) return texts.share.stopEveryone;
    return texts.share.stop(who);
  }
</script>

<Button aria-label={labels.share} onclick={show}>
  {short ? labels.shareShort : labels.share}
</Button>

<Dialog
  bind:open
  title={texts.share.title(title)}
  description={texts.share.intro(adding)}
>
  {#if open}
    {#key id}
      <SharePanel
        {ctx}
        object={id}
        {formats}
        roles={shareRoles(adding, texts)}
        links={false}
        everyone
        changeRoles
        heading={false}
        confirmRemove={question}
        onchange={() => onchange?.(openedFor)}
      />
    {/key}
    <p class="backup">{texts.share.backup}</p>
    <div aria-live="polite">
      {#if count}<p class="count">{count}</p>{/if}
    </div>
  {/if}
  {#snippet actions()}
    <Button
      variant="primary"
      onclick={() => {
        open = false;
      }}
    >
      {texts.share.done}
    </Button>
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
