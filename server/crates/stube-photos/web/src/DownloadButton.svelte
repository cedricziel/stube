<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { untrack } from "svelte";
  import { Button } from "@stube/ui";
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
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    target: Target;
    locale?: string;
  } = $props();

  type Note = Outcome;

  let note: Note | undefined = $state();
  let busy = $state(false);
  let run = 0;

  /** What the button acts on: a note about another selection is not about this one. */
  const key = $derived("album" in target ? target.album : target.assets.map((asset) => asset.id).join(" "));
  let seen = untrack(() => key);
  $effect(() => {
    if (key === seen) return;
    seen = key;
    run += 1;
    note = undefined;
    busy = false;
  });

  async function start(): Promise<void> {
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

<Button loading={busy} onclick={() => void start()}>{messages.label}</Button>
<!-- Always in the page, so a screen reader that watches it sees the text arrive. Not a `status`
     region: the page keeps exactly one of those. -->
<span class="note" aria-live="polite">{text}</span>
{#if retry}
  <Button variant="quiet" onclick={() => void start()}>
    {note?.kind === "started" ? messages.notStarted : messages.tryAgain}
  </Button>
{/if}

<style>
  .note {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
