<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, ProgressBar, StatGrid } from "@stube/ui";
  import { untrack } from "svelte";
  import { sizeText } from "./download.ts";
  import { libraryImport as library } from "./library-imports.ts";
  import { receiptCsv, tally } from "./library-receipt.ts";
  import { sayNote } from "./library-notes.ts";
  import { saveBlob } from "./save.ts";
  import { importTexts } from "./texts/import-en.ts";

  let {
    ctx,
    open = $bindable(),
    onlanded,
  }: {
    ctx: ModuleContext;
    open: boolean;
    /** Imported photos are in the library or in an album. */
    onlanded: () => void;
  } = $props();

  const words = importTexts();

  // It goes through the window that opened last, and goes on once that closes.
  untrack(() => {
    library.attach({
      api: ctx.api,
      household: ctx.session.householdId,
      progress: (taskId, state) => {
        ctx.progress(
          taskId,
          state?.label
            ? { ...state, label: sayNote(state.label, words) }
            : state,
        );
      },
    });
  });

  let view = $state.raw(library.view);
  // Every chunk is reported; the dialog redraws at most once a frame.
  $effect(() => {
    let frame = 0;
    const read = (): void => {
      frame = 0;
      view = library.view;
    };
    read();
    const stops = [
      library.subscribe(() => {
        frame ||= requestAnimationFrame(read);
      }),
      library.onLanded(() => {
        onlanded();
      }),
    ];
    return () => {
      for (const stop of stops) stop();
      cancelAnimationFrame(frame);
    };
  });

  let folder: HTMLInputElement | undefined = $state();
  let zips: HTMLInputElement | undefined = $state();
  function choose(event: Event & { currentTarget: HTMLInputElement }): void {
    const files = [...(event.currentTarget.files ?? [])];
    event.currentTarget.value = "";
    void library.choose(files);
  }

  /** More rows than this belong in the saved receipt. */
  const SHOWN = 200;

  const busy = $derived(
    ["reading", "checking", "running"].includes(view.phase),
  );
  const summary = $derived(view.summary);
  const existing = $derived(
    summary?.albums.filter((album) => album.existing).length ?? 0,
  );
  const found = $derived(
    summary
      ? [
          { label: words.found.photos, value: summary.photos },
          { label: words.found.videos, value: summary.videos },
          { label: words.found.albums, value: summary.albums.length },
          { label: words.found.fresh, value: summary.fresh },
          { label: words.found.known, value: summary.known },
          { label: words.found.copies, value: summary.copies },
        ]
      : [],
  );
  /** Whether nothing says that a part of the export is missing or could not be imported. */
  const whole = $derived(
    summary !== null &&
      summary.unreadable.length === 0 &&
      summary.missing.length === 0 &&
      summary.refused === 0 &&
      summary.orphans === 0 &&
      summary.broken === 0 &&
      summary.undetailed === 0,
  );
  const names = (all: readonly string[]): string =>
    all.length > 5
      ? words.andMore(all.slice(0, 5).join(", "), all.length - 5)
      : all.join(", ");
  const results = $derived(
    view.phase === "finished" ? tally(library.receipt(), words) : [],
  );
  const waiting = $derived(
    view.phase === "reading"
      ? words.reading
      : view.phase === "checking"
        ? words.checking
        : view.total > 0
          ? words.importing
          : words.filling,
  );
</script>

{#snippet albums()}
  {#if summary && summary.albums.length > 0}
    <details>
      <summary>{words.albumList(summary.albums.length)}</summary>
      <ul>
        {#each summary.albums as album (album.title)}
          <li>
            <bdi>{album.title}</bdi> · {words.albumHolds(
              album.count,
            )}{album.existing ? ` · ${words.addedToYours}` : ""}{album.note
              ? ` · ${sayNote(album.note, words)}`
              : ""}
          </li>
        {/each}
      </ul>
    </details>
  {/if}
{/snippet}

{#snippet missing()}
  {#if summary && !whole}
    <div role="alert">
      {#if summary.unreadable.length > 0}
        <p>
          {words.unreadable(
            names(summary.unreadable),
            summary.unreadable.length,
          )}
        </p>
      {/if}
      {#if summary.missing.length > 0}
        <p>{words.absent(names(summary.missing), summary.missing.length)}</p>
      {/if}
      {#if summary.refused > 0}
        <p>{words.refused(summary.refused, view.phase === "finished")}</p>
      {/if}
      {#if summary.broken > 0}<p>{words.broken(summary.broken)}</p>{/if}
      {#if summary.undetailed > 0}<p>
          {words.undetailed(summary.undetailed)}
        </p>{/if}
      {#if summary.orphans > 0}<p>{words.orphans(summary.orphans)}</p>{/if}
    </div>
  {/if}
{/snippet}

{#snippet attention()}
  {#if summary && summary.attention.length > 0}
    <details>
      <summary>{words.attention(summary.attention.length)}</summary>
      <ul>
        {#each summary.attention.slice(0, SHOWN) as item, index (index)}
          <li><bdi>{item.path}</bdi> · {sayNote(item.note, words)}</li>
        {/each}
      </ul>
      {#if summary.attention.length > SHOWN}
        <p>{words.more(summary.attention.length - SHOWN)}</p>
      {/if}
    </details>
  {/if}
{/snippet}

<Dialog bind:open title={words.title}>
  <div class="body">
    <input
      bind:this={folder}
      type="file"
      webkitdirectory
      hidden
      aria-label={words.folder}
      onchange={choose}
    />
    <input
      bind:this={zips}
      type="file"
      multiple
      accept=".zip,application/zip"
      hidden
      aria-label={words.zips}
      onchange={choose}
    />
    {#if view.reason}<p role="alert">{sayNote(view.reason, words)}</p>{/if}
    {#if view.phase === "choose"}
      <p>{words.intro}</p>
      <p>{words.private}</p>
    {:else if busy}
      <ProgressBar label={waiting} value={view.fraction ?? undefined} />
      <!-- Only the phase is announced; the count would speak for every file. -->
      <p role="status">{waiting}</p>
      {#if view.total > 0}<p>{words.progress(view.done, view.total)}</p>{/if}
      {#if view.phase === "running"}
        <p>{words.keepOpen}</p>
      {/if}
    {:else if summary && view.phase === "finished"}
      <StatGrid stats={results} variant="compact" />
      {@render missing()}
      <p role="status">
        {view.unfinished
          ? words.unfinished
          : !whole
            ? words.incomplete
            : summary.attention.length > 0
              ? words.look
              : words.done}
        {summary.unreadable.length > 0
          ? words.receiptPartly
          : words.receiptAll(summary.entries)}
      </p>
      {@render albums()}
      {@render attention()}
    {:else if summary}
      {#if view.phase === "stopped"}
        {@render missing()}
        <p role="status">
          {words.stopped}
          <!-- A reason says itself what to do. -->
          {view.reason ? "" : words.continueHint}
        </p>
      {:else}
        <StatGrid stats={found} variant="compact" />
        {@render missing()}
        {#if !view.unfinished && whole}
          <p role="status">
            {words.allThere(summary.trash + summary.leftOut > 0)}
          </p>
        {/if}
        <ul class="facts">
          <li>{words.onlyYou}</li>
          {#if summary.trash > 0}<li>{words.trash(summary.trash)}</li>{/if}
          {#if summary.archived > 0}<li>
              {words.archived(summary.archived)}
            </li>{/if}
          {#if summary.others > 0}<li>{words.others(summary.others)}</li>{/if}
          {#if summary.leftOut > 0}<li>
              {words.leftOut(summary.leftOut)}
            </li>{/if}
          {#if summary.shared > 0}<li>{words.shared(summary.shared)}</li>{/if}
          {#if existing > 0}<li>{words.joins(existing)}</li>{/if}
          {#if summary.detailing > 0}<li>
              {words.detailing(summary.detailing)}
            </li>{/if}
          {#if summary.known > 0}<li>{words.known}</li>{/if}
        </ul>
      {/if}
      {@render albums()}
      {@render attention()}
    {/if}
  </div>
  {#snippet actions()}
    {#if busy}
      <Button
        onclick={() => {
          library.stop();
        }}
      >
        {words.stop}
      </Button>
      {#if view.phase === "running"}
        <Button variant="primary" onclick={() => (open = false)}>
          {words.close}
        </Button>
      {/if}
    {:else if view.phase === "choose"}
      <Button variant="quiet" class="slight" onclick={() => (open = false)}>
        {words.close}
      </Button>
      <Button onclick={() => zips?.click()}>{words.chooseZips}</Button>
      <Button
        variant={view.again ? "secondary" : "primary"}
        onclick={() => folder?.click()}
      >
        {words.chooseFolder}
      </Button>
      {#if view.again}
        <Button variant="primary" onclick={() => void library.again()}>
          {words.tryAgain}
        </Button>
      {/if}
    {:else}
      <Button
        variant="quiet"
        onclick={() => {
          library.reset();
        }}
      >
        {words.another}
      </Button>
      {#if view.phase !== "ready"}
        <Button
          onclick={() => {
            saveBlob(
              new Blob([receiptCsv(library.receipt(), words)], {
                type: "text/csv",
              }),
              "library-import-receipt.csv",
            );
          }}
        >
          {words.save}
        </Button>
      {/if}
      {#if view.unfinished}
        <Button variant="primary" onclick={() => void library.start()}>
          {view.phase === "stopped"
            ? words.continue
            : view.phase === "finished"
              ? words.tryAgain
              : summary && summary.fresh > 0
                ? words.start(
                    summary.fresh,
                    sizeText(summary.freshBytes, words.locale),
                  )
                : summary && summary.detailing > 0
                  ? words.addDetails(summary.detailing)
                  : words.fill}
        </Button>
      {:else}
        <Button variant="primary" onclick={() => (open = false)}>
          {words.finish}
        </Button>
      {/if}
    {/if}
  {/snippet}
</Dialog>

<style>
  .body {
    overflow-wrap: anywhere;
  }
  p,
  details,
  ul {
    margin: var(--space-2) 0;
  }
  ul {
    padding-inline-start: var(--space-5);
  }
  details ul {
    max-block-size: calc(var(--space-16) * 3);
    overflow-y: auto;
  }
  /* Close has no border: with less padding the three German buttons keep to one row. */
  :global(button.button.slight) {
    padding-inline: var(--space-2);
  }
  [role="alert"] {
    color: var(--danger);
  }
</style>
