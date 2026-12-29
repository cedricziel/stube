<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    IconButton,
    ProblemView,
    Select,
    Spinner,
    Table,
    type TableColumn,
    type TableSort,
    TextField,
  } from "@stube/ui";
  import { onDestroy, untrack } from "svelte";
  import { type Space, toProblem } from "./api.ts";
  import type { Formats } from "./format.ts";
  import { onNoted, showAmount, showDay } from "./paperwork.ts";
  import {
    BEST,
    type Column,
    type Filter,
    type PaperworkFile,
    type Order,
    PaperworkPages,
    filterOf,
    paperworkPath,
    sorted,
    tableOf,
    yearsOf,
  } from "./paperwork-list.ts";
  import { saveBlob } from "./save.ts";
  import { TYPING_DELAY } from "./search.ts";

  /** The place Paperwork: every letter and bill that the person can see, whatever its folder. */
  let {
    ctx,
    formats,
    query,
    readSpaces,
    onopen,
    onfolder,
  }: {
    ctx: ModuleContext;
    formats: Formats;
    /** The window's, with the year and the words. */
    query: URLSearchParams;
    readSpaces: () => Promise<readonly Space[]>;
    onopen: (file: PaperworkFile) => void;
    /** Shows a file in its folder. */
    onfolder: (file: PaperworkFile) => void;
  } = $props();

  const filter = $derived(filterOf(query));
  function onfilter(next: Filter): void {
    ctx.navigate(paperworkPath(next), { replace: true });
  }

  const gone = new AbortController();
  onDestroy(() => {
    gone.abort();
  });
  const signal = untrack(() => AbortSignal.any([ctx.signal, gone.signal]));
  const locale = untrack(() => ctx.session.locale);

  /** Hub saves only files that Stube has, by their ID, and no table that a page made. */
  const inBrowser = untrack(() => ctx.objects.save === undefined);

  let years = $state.raw<readonly string[]>([]);
  let pages = $state.raw<PaperworkPages>();
  /** What `pages` held when it last changed. */
  let shown = $state.raw<Pick<PaperworkPages, "rows" | "more" | "cut" | "whole">>();
  let problem = $state.raw<ProblemError | null>(null);
  let loading = $state(true);
  let moreFailed = $state(false);
  let order = $state.raw<Order | null>(null);
  let saving = $state(false);
  let words = $state(untrack(() => filter.words));
  let sent = untrack(() => filter.words);
  /** Bumped to read the same filter again. */
  let attempt = $state(0);

  onDestroy(
    onNoted(() => {
      attempt += 1;
    }),
  );
  $effect(() => {
    // Back and forward change the words as well.
    if (filter.words !== sent) words = sent = filter.words;
  });

  const year = $derived(filter.year);
  const asked = $derived(filter.words);
  let last = untrack(() => filter.words);
  $effect(() => {
    if (attempt < 0) return;
    const run = new AbortController();
    const typed = asked !== last;
    last = asked;
    const next = new PaperworkPages(ctx.api, { year, words: asked }, AbortSignal.any([signal, run.signal]));
    loading = true;
    const timer = setTimeout(() => void first(next, run.signal), typed ? TYPING_DELAY : 0);
    return () => {
      clearTimeout(timer);
      run.abort();
    };
  });
  $effect(() => {
    if (attempt < 0) return;
    yearsOf(ctx.api, signal).then(
      (all) => {
        years = all;
      },
      (error: unknown) => {
        if (!signal.aborted) console.error(error);
      },
    );
  });

  function take(from: PaperworkPages): void {
    const { rows, more, cut, whole } = from;
    shown = { rows, more, cut, whole };
  }

  async function first(next: PaperworkPages, run: AbortSignal): Promise<void> {
    try {
      await next.first();
      if (run.aborted) return;
      // Another filter starts in its own order; the same one keeps what the person chose.
      if (next.filter.year !== pages?.filter.year || next.filter.words !== pages.filter.words)
        order =
          next.whole && next.filter.year && !next.filter.words
            ? { column: "date", direction: "descending" }
            : null;
      if (!next.whole) order = null;
      pages = next;
      take(next);
      problem = null;
      moreFailed = false;
    } catch (error) {
      if (run.aborted || signal.aborted) return;
      problem = toProblem(error);
    }
    loading = false;
  }

  async function more(): Promise<void> {
    const from = pages;
    if (!from || loading) return;
    loading = true;
    moreFailed = false;
    try {
      await from.next();
      if (from.over) return;
      take(from);
    } catch (error) {
      if (from.over) return;
      console.error(error);
      moreFailed = true;
    }
    loading = false;
  }

  function retry(): void {
    problem = null;
    attempt += 1;
  }

  const rows = $derived(
    order && shown ? sorted(shown.rows, order, formats.collator) : (shown?.rows ?? []),
  );
  /** Whether the rows are those of the filter, not of the one before it. */
  const current = $derived(pages?.filter.year === year && pages.filter.words === asked);
  const filtered = $derived(year !== "" || asked.trim() !== "");
  const options = $derived([
    { value: "", label: "All years" },
    ...[...new Set([...(year ? [year] : []), ...years])]
      .sort((a, b) => b.localeCompare(a))
      .map((value) => ({ value, label: value })),
  ]);
  const columns = $derived<TableColumn<PaperworkFile>[]>(
    (
      [
        { id: "name", header: "Name", priority: 1, render: ({ name }) => name },
        { id: "supplier", header: "Sender", render: ({ paperwork }) => paperwork.supplier ?? "" },
        {
          id: "date",
          header: "Date on it",
          render: ({ paperwork: { document_date: day } }) => (day ? showDay(day, locale) : ""),
        },
        {
          id: "amount",
          header: "Amount",
          align: "end",
          render: ({ paperwork: { amount_minor: amount, currency } }) =>
            amount != null && currency ? showAmount(amount, currency, locale) : "",
        },
      ] satisfies TableColumn<PaperworkFile>[]
    ).map((column) => ({ ...column, sortable: shown?.whole === true })),
  );

  async function download(): Promise<void> {
    if (saving) return;
    saving = true;
    // The person may choose another year or order while this runs.
    const [wanted, by] = [filter, order];
    try {
      const [all, spaces] = await Promise.all([
        new PaperworkPages(ctx.api, wanted, signal).all(),
        readSpaces(),
      ]);
      const table = await tableOf(
        ctx,
        by ? sorted(all, by, formats.collator) : all,
        spaces,
        signal,
      );
      saveBlob(
        new Blob([table], { type: "text/csv;charset=utf-8" }),
        wanted.year ? `Paperwork ${wanted.year}.csv` : "Paperwork.csv",
      );
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      ctx.toast("The list could not be read to its end, so no file was saved. Try again.", {
        kind: "error",
      });
    } finally {
      saving = false;
    }
  }
</script>

<div class="paperwork">
  <div class="filter">
    <Select
      label="Year"
      {options}
      value={year}
      onchange={(value: string) => {
        onfilter({ year: value, words: asked });
      }}
    />
    <div class="words">
      <TextField
        label="Search paperwork"
        type="search"
        placeholder="Sender, amount or words"
        autocomplete="off"
        bind:value={words}
        oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
          sent = event.currentTarget.value;
          onfilter({ year, words: sent });
        }}
      />
    </div>
    {#if inBrowser}
      <Button
        loading={saving}
        disabled={problem !== null || !current || rows.length === 0}
        onclick={() => void download()}
      >
        Download list
      </Button>
    {:else}
      <p class="hint">To download this list, open Files in a browser.</p>
    {/if}
  </div>
  <p class="cut" role="status">
    {#if shown?.cut}
      {inBrowser ? "The list and the download hold" : "The list holds"} only the {BEST} best matches.{year ? "" : " Pick a year to see fewer."}
    {/if}
  </p>
  {#if problem}
    <ProblemView {problem} onretry={retry} />
    {#if problem.type === "about:blank"}
      <div class="center"><Button onclick={retry}>Try again</Button></div>
    {/if}
  {:else if !shown}
    <div class="center"><Spinner label="Loading" /></div>
  {:else if rows.length === 0 && !loading}
    {#if filtered}
      <EmptyState icon="search" title="Nothing found" description="Try another year or other words." />
    {:else}
      <EmptyState
        icon="file-text"
        title="No paperwork yet"
        description="Letters that you add with Add paperwork are listed here. For any other file, add its sender, date or amount in Details."
      />
    {/if}
  {:else}
    <Table
      label="Paperwork"
      {columns}
      {rows}
      sort={order}
      onSortChange={(next: TableSort) => {
        order = next && { column: next.column as Column, direction: next.direction };
      }}
      {loading}
      hasMore={shown.more && !moreFailed}
      onLoadMore={() => void more()}
      actionHeader="Folder"
    >
      {#snippet cell(column: TableColumn<PaperworkFile>, row: PaperworkFile)}
        {#if column.id === "name"}
          <span class="name">
            <Button
              variant="quiet"
              onclick={() => {
                onopen(row);
              }}
            >
              {row.name}
            </Button>
          </span>
        {:else}
          {column.render(row)}
        {/if}
      {/snippet}
      {#snippet actions(row: PaperworkFile)}
        <IconButton
          label="Show {row.name} in its folder"
          icon="folder"
          onclick={() => {
            onfolder(row);
          }}
        />
      {/snippet}
    </Table>
    {#if moreFailed}
      <div class="center">
        <p role="alert">The rest could not be loaded.</p>
        <Button onclick={() => void more()}>Try again</Button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .paperwork {
    block-size: 100%;
    overflow-y: auto;
    padding: var(--space-3);
  }
  .filter {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: var(--space-3);
  }
  .words {
    flex: 1;
    min-inline-size: min(100%, 14rem);
  }
  .hint {
    margin: 0;
    align-self: center;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .cut {
    margin-block: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  /* The name stands above its own values, as the button has no visible edge. */
  .name {
    display: block;
    margin-inline-start: calc(-1 * var(--space-4));
  }
  .center {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    padding: var(--space-4);
  }
</style>
