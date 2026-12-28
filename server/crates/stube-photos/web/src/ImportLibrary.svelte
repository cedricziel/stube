<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, ProgressBar, StatGrid } from "@stube/ui";
  import { untrack } from "svelte";
  import { sizeText } from "./download.ts";
  import { libraryImport as library } from "./library-imports.ts";
  import { receiptCsv, tally } from "./library-receipt.ts";
  import { saveBlob } from "./save.ts";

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

  // It goes through the window that opened last, and goes on once that closes.
  untrack(() => {
    library.attach({
      api: ctx.api,
      household: ctx.session.householdId,
      progress: (taskId, state) => {
        ctx.progress(taskId, state);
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
  const number = new Intl.NumberFormat();
  const things = (count: number, one: string, many = `${one}s`): string =>
    `${number.format(count)} ${count === 1 ? one : many}`;

  const busy = $derived(["reading", "checking", "running"].includes(view.phase));
  const summary = $derived(view.summary);
  const existing = $derived(summary?.albums.filter((album) => album.existing).length ?? 0);
  const found = $derived(
    summary
      ? [
          { label: "Photos", value: summary.photos },
          { label: "Videos", value: summary.videos },
          { label: "Albums", value: summary.albums.length },
          { label: "New", value: summary.fresh },
          { label: "Already in Stube", value: summary.known },
          { label: "Identical copies", value: summary.copies },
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
    all.length > 5 ? `${all.slice(0, 5).join(", ")} and ${number.format(all.length - 5)} more` : all.join(", ");
  const results = $derived(view.phase === "finished" ? tally(library.receipt()) : []);
  const waiting = $derived(
    view.phase === "reading"
      ? "Reading the export"
      : view.phase === "checking"
        ? "Checking what is already in Stube"
        : view.total > 0
          ? "Importing"
          : "Waiting for Photos and filling albums",
  );
</script>

{#snippet albums()}
  {#if summary && summary.albums.length > 0}
    <details>
      <summary>Albums ({number.format(summary.albums.length)})</summary>
      <ul>
        {#each summary.albums as album (album.title)}
          <li>
            <bdi>{album.title}</bdi> · {things(album.count, "item")}{album.existing
              ? " · added to your album of this name"
              : ""}{album.note ? ` · ${album.note}` : ""}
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
          {names(summary.unreadable)} could not be read, so this import is not complete. Download {summary.unreadable
            .length === 1
            ? "it again as a ZIP file"
            : "them again as ZIP files"}, then choose all parts together. Keep your old library until then.
        </p>
      {/if}
      {#if summary.missing.length > 0}
        <p>
          {names(summary.missing)}
          {summary.missing.length === 1 ? "is" : "are"} not in this selection. Keep your old library until all parts are imported.
        </p>
      {/if}
      {#if summary.refused > 0}
        <p>
          {things(summary.refused, "file")}
          {view.phase === "finished" ? (summary.refused === 1 ? "was not" : "were not") : "cannot be"} imported. The names
          are under Needs attention.
        </p>
      {/if}
      {#if summary.broken > 0}
        <p>
          {things(summary.broken, "description")} in this selection could not be read. Dates, places, captions or an album
          title may be missing. Keep your old library, or look the files up under Needs attention.
        </p>
      {/if}
      {#if summary.undetailed > 0}
        <p>
          {things(summary.undetailed, "item")} already in Stube {summary.undetailed === 1 ? "does" : "do"} not have
          {summary.undetailed === 1 ? "its" : "their"} details from the export. The reasons are under Needs attention.
        </p>
      {/if}
      {#if summary.orphans > 0}
        <p>
          {things(summary.orphans, "description")} in this selection certainly {summary.orphans === 1 ? "fits" : "fit"} no
          picture. A part may be missing, or the export cut off a long name. The names are under Needs attention.
        </p>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet attention()}
  {#if summary && summary.attention.length > 0}
    <details>
      <summary>
        Needs attention ({number.format(summary.attention.length)})
      </summary>
      <ul>
        {#each summary.attention.slice(0, SHOWN) as item, index (index)}
          <li><bdi>{item.path}</bdi> · {item.note}</li>
        {/each}
      </ul>
      {#if summary.attention.length > SHOWN}
        <p>
          {things(summary.attention.length - SHOWN, "more item")} in the receipt.
        </p>
      {/if}
    </details>
  {/if}
{/snippet}

<Dialog bind:open title="Import an exported library">
  <div class="body">
    <input bind:this={folder} type="file" webkitdirectory hidden aria-label="Export folder" onchange={choose} />
    <input
      bind:this={zips}
      type="file"
      multiple
      accept=".zip,application/zip"
      hidden
      aria-label="Export ZIP files"
      onchange={choose}
    />
    {#if view.reason}<p role="alert">{view.reason}</p>{/if}
    {#if view.phase === "choose"}
      <p>
        Choose the photo library you downloaded: the unpacked folder, or all of its ZIP files together. Dates, places,
        captions and albums come along.
      </p>
      <p>It is read on this computer. Nothing is stored in Stube until you confirm.</p>
    {:else if busy}
      <ProgressBar label={waiting} value={view.fraction ?? undefined} />
      <!-- Only the phase is announced; the count would speak for every file. -->
      <p role="status">{waiting}</p>
      {#if view.total > 0}<p>{number.format(view.done)} of {number.format(view.total)}</p>{/if}
      {#if view.phase === "running"}
        <p>You can close this dialog. Keep this browser tab open until the import is done.</p>
      {/if}
    {:else if summary && view.phase === "finished"}
      <StatGrid stats={results} variant="compact" />
      {@render missing()}
      <p role="status">
        {view.unfinished
          ? "Some items are not done yet."
          : !whole
            ? "The import ended, but it is not complete."
            : summary.attention.length > 0
              ? "Everything is done. Look at what needs attention."
              : "Everything is done."}
        {summary.unreadable.length > 0
          ? "The receipt lists only what could be read."
          : `The receipt accounts for all ${things(summary.entries, "file")} in this selection.`}
      </p>
      {@render albums()}
      {@render attention()}
    {:else if summary}
      {#if view.phase === "stopped"}
        {@render missing()}
        <p role="status">
          The import stopped. What was imported stays.
          <!-- A reason says itself what to do. -->
          {view.reason ? "" : "Continue now, or choose the same export again later."}
        </p>
      {:else}
        <StatGrid stats={found} variant="compact" />
        {@render missing()}
        {#if !view.unfinished && whole}
          <p role="status">
            {summary.trash + summary.leftOut > 0 ? "Everything that is not left out" : "Everything in this selection"} is
            already in Stube.
          </p>
        {/if}
        <ul class="facts">
          <li>Only you can see the imported photos and albums. Sharing is not carried over.</li>
          {#if summary.trash > 0}<li>
              {things(summary.trash, "item")} from the trash will be left out.
            </li>{/if}
          {#if summary.archived > 0}
            <li>
              {things(summary.archived, "archived item")} will be imported like the others.
            </li>
          {/if}
          {#if summary.others > 0}
            <li>
              {things(summary.others, "item")} of a type Photos cannot show will be kept in Files.
            </li>
          {/if}
          {#if summary.leftOut > 0}
            <li>{things(summary.leftOut, "other file")} will be left out.</li>
          {/if}
          {#if summary.shared > 0}
            <li>
              {things(summary.shared, "item")} that you see in Stube {summary.shared === 1 ? "is" : "are"} not stored in your
              own space, for example because others share {summary.shared === 1 ? "it" : "them"} with you or because {summary.shared ===
              1
                ? "it lies"
                : "they lie"} on an external drive. You get your own copy.
            </li>
          {/if}
          {#if existing > 0}
            <li>
              {things(existing, "album")} will be added to {existing === 1 ? "an album" : "albums"} you already have with
              the same name.
            </li>
          {/if}
          {#if summary.detailing > 0}
            <li>
              {things(summary.detailing, "item")} already in Stube will get a file with {summary.detailing === 1
                ? "its"
                : "their"} details from the export. Photos uses it only for what is missing.
            </li>
          {/if}
          {#if summary.known > 0}
            <li>Photos already in Stube are not sent again or replaced. They still join their albums.</li>
          {/if}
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
        Stop
      </Button>
      {#if view.phase === "running"}
        <Button variant="primary" onclick={() => (open = false)}>Close</Button>
      {/if}
    {:else if view.phase === "choose"}
      <Button variant="quiet" onclick={() => (open = false)}>Close</Button>
      <Button onclick={() => zips?.click()}>Choose ZIP files</Button>
      <Button variant={view.again ? "secondary" : "primary"} onclick={() => folder?.click()}>Choose folder</Button>
      {#if view.again}
        <Button variant="primary" onclick={() => void library.again()}>Try again</Button>
      {/if}
    {:else}
      <Button
        variant="quiet"
        onclick={() => {
          library.reset();
        }}
      >
        Choose another export
      </Button>
      {#if view.phase !== "ready"}
        <Button
          onclick={() => {
            saveBlob(new Blob([receiptCsv(library.receipt())], { type: "text/csv" }), "library-import-receipt.csv");
          }}
        >
          Save receipt
        </Button>
      {/if}
      {#if view.unfinished}
        <Button variant="primary" onclick={() => void library.start()}>
          {view.phase === "stopped"
            ? "Continue"
            : view.phase === "finished"
              ? "Try again"
              : summary && summary.fresh > 0
                ? `Import ${things(summary.fresh, "item")} (${sizeText(summary.freshBytes)})`
                : summary && summary.detailing > 0
                  ? `Add details to ${things(summary.detailing, "item")}`
                  : "Fill albums"}
        </Button>
      {:else}
        <Button variant="primary" onclick={() => (open = false)}>Done</Button>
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
  [role="alert"] {
    color: var(--danger);
  }
</style>
