<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { untrack } from "svelte";
  import { Button, IconButton } from "@stube/ui";
  import { download, type Outcome, type Target } from "./download.ts";
  import { messages } from "./download-messages.ts";

  /**
   * **Download** for a selection or an album, and what it did in words beside it. A browser does not
   * tell the page that a download it was handed failed, so the note of a started one carries
   * "Try again", which asks for a new address.
   */
  let {
    api,
    signal,
    target,
    locale,
    compact = false,
    label = messages.label,
    opener,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    target: Target;
    locale?: string | undefined;
    compact?: boolean;
    label?: string | undefined;
    /** Where a menu starts the download: what takes focus back, as there is no button. */
    opener?: (() => HTMLElement | null | undefined) | undefined;
  } = $props();

  type Note = Outcome;

  let note: Note | undefined = $state();
  let busy = $state(false);
  let run = 0;

  /** What the button acts on: a note about another selection is not about this one. */
  const key = $derived(
    "album" in target ? target.album : target.assets.join(" "),
  );
  let seen = untrack(() => key);
  $effect(() => {
    if (key === seen) return;
    seen = key;
    run += 1;
    note = undefined;
    busy = false;
  });

  export async function start(): Promise<void> {
    if (busy) return;
    const mine = ++run;
    busy = true;
    note = undefined;
    try {
      const outcome = await download(api, target, signal, locale);
      if (mine === run && !signal.aborted) note = outcome;
    } catch {
      if (mine === run && !signal.aborted) note = { kind: "failed" };
    } finally {
      if (mine === run) busy = false;
    }
  }

  function close(event: MouseEvent): void {
    const line = (event.currentTarget as Element).closest("[data-download-note]");
    // The button that was pressed to get the message stands right before its line.
    (opener ? opener() : (line?.previousElementSibling as HTMLElement | null))?.focus();
    note = undefined;
  }

  const text = $derived.by((): string => {
    if (!note) return "";
    switch (note.kind) {
      case "nothing":
        return messages.nothing;
      case "started":
        return messages.starting(note.coming);
      case "file":
        return note.clipGone ? messages.withoutClip : "";
      case "gone":
        return messages.gone;
      case "failed":
        return messages.failed;
    }
  });
  const retry = $derived(note?.kind === "started" || note?.kind === "gone" || note?.kind === "failed");
</script>

{#if opener}
  <!-- Started from a menu; only what comes of it is shown. -->
{:else if compact}
  <IconButton
    {label}
    icon="download"
    aria-busy={busy || undefined}
    onclick={() => void start()}
  />
{:else}
  <Button loading={busy} onclick={() => void start()}>{label}</Button>
{/if}
<!-- The note takes a row of its own below the buttons, so that it moves none of them. It is always in
     the page, so that a screen reader which watches it sees the text arrive; it is not a `status`
     region, as the page keeps exactly one of those. -->
<span class="line" class:empty={!text && !retry} data-download-note>
  <span class="note" aria-live="polite">{text}</span>
  {#if retry}
    <Button variant="quiet" onclick={() => void start()}>
      {note?.kind === "started" ? messages.notStarted : messages.tryAgain}
    </Button>
  {/if}
  {#if text || retry}
    <IconButton label="Close message" icon="close" size="sm" onclick={close} />
  {/if}
</span>

<style>
  /* A row below the buttons of a flex container that wraps, flush with the text around it. */
  .line {
    display: flex;
    flex: 0 0 100%;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-start;
    column-gap: var(--space-2);
  }
  /* Nothing to say: no row and no gap in the flex container, yet still there for a screen reader. */
  .line.empty {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .note {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
