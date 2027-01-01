<script lang="ts">
  import { type ModuleContext, fillRoute } from "@stube/sdk";
  import { IconButton } from "@stube/ui";
  import { untrack } from "svelte";
  import { Formats } from "./format.ts";
  import { type Left, rowsOf } from "./link-rows.ts";
  import { type Listed, Listing } from "./listing.ts";
  import { handedTexts } from "./texts/handed.ts";

  /** Goes from one file of a shared folder to the one before or after it, in the order of the list. */
  let {
    ctx,
    folder,
    id,
    left,
  }: {
    ctx: ModuleContext;
    folder: string;
    /** The file shown. */
    id: string;
    /** The list it was opened from; without it the files go by name. */
    left: Left | undefined;
  } = $props();

  const { link: t } = handedTexts();
  const { collator } = untrack(
    () => new Formats(ctx.session.locale, ctx.session.timeZone),
  );
  const order = untrack(
    () => left?.order ?? { sort: "name" as const, descending: false },
  );
  const leave = new AbortController();
  const listing = untrack(
    () =>
      new Listing(
        ctx.api,
        folder,
        order,
        AbortSignal.any([ctx.signal, leave.signal]),
        (now) => (listed = now),
      ),
  );
  let listed = $state.raw<Listed>();

  $effect(() => {
    void (async () => {
      const kept = left?.kept;
      if (kept?.folder !== folder || !listing.resume(kept))
        await listing.start();
      await listing.seek(untrack(() => id));
      listed = listing.listed;
    })().catch((error: unknown) => {
      // The file shows without the others.
      if (!leave.signal.aborted && !ctx.signal.aborted) console.error(error);
    });
    return () => {
      leave.abort();
    };
  });

  const files = $derived(
    listed
      ? rowsOf(listed, order, collator).filter(({ kind }) => kind === "file")
      : [],
  );
  const at = $derived(files.findIndex((file) => file.id === id));
  const before = $derived(files[at - 1]);
  const after = $derived(at < 0 ? undefined : files[at + 1]);

  $effect(() => {
    if (at >= 0 && !after && listed?.more === "idle") void listing.more();
  });

  let bar: HTMLElement | undefined = $state();
  /** The button pressed last. */
  let pressed: EventTarget | null = null;
  const atStart = $derived(!before);
  const atEnd = $derived(!after && listed?.more === undefined);
  /** A button with nothing left its way hands the focus to the other one. */
  $effect(() => {
    const [back, on] = bar?.querySelectorAll("button") ?? [];
    if (atEnd && pressed !== null && pressed === on) back?.focus();
    else if (atStart && pressed !== null && pressed === back) on?.focus();
  });

  function go(to: { readonly id: string } | undefined): void {
    if (!to) return;
    // In place of the file before, so that the browser's Back leads to the list as well.
    ctx.navigate(
      `${fillRoute("/file/{id}", { id: to.id })}?from=${encodeURIComponent(folder)}`,
      { replace: true },
    );
  }

  function press(
    event: MouseEvent,
    to: { readonly id: string } | undefined,
  ): void {
    pressed = event.currentTarget;
    go(to);
  }

  /** What uses the arrow keys itself: a player, a field, and text that scrolls sideways. */
  const OWN = "audio, video, input, textarea, select, pre, [contenteditable]";

  function onkeydown(event: KeyboardEvent): void {
    const other = [event.altKey, event.ctrlKey, event.metaKey, event.shiftKey];
    if (event.defaultPrevented || other.includes(true)) return;
    const [target] = event.composedPath();
    if (target instanceof Element && target.closest(OWN)) return;
    if (event.key === "ArrowLeft") go(before);
    else if (event.key === "ArrowRight") go(after);
  }
</script>

<svelte:window {onkeydown} />

{#if before ?? after}
  <nav aria-label={t.files} bind:this={bar}>
    <IconButton
      icon="chevron-left"
      size="lg"
      label={t.previous}
      disabled={!before}
      onclick={(event: MouseEvent) => {
        press(event, before);
      }}
    />
    <IconButton
      icon="chevron-right"
      size="lg"
      label={t.next}
      disabled={!after}
      onclick={(event: MouseEvent) => {
        press(event, after);
      }}
    />
  </nav>
{/if}

<style>
  nav {
    display: flex;
    justify-content: center;
    gap: var(--space-6);
    padding: var(--space-1) var(--space-3);
    border-block-start: 1px solid var(--line);
    background: var(--surface);
  }
</style>
