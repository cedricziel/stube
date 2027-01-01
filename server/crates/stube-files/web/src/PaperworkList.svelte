<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    Checkbox,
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
  import { onDestroy, tick, untrack } from "svelte";
  import { type Space, toProblem } from "./api.ts";
  import DescribeLetters from "./DescribeLetters.svelte";
  import type { Formats } from "./format.ts";
  import { type Paperwork, onNoted, showAmount, showDay } from "./paperwork.ts";
  import {
    BEST,
    type Column,
    type Filter,
    type PaperworkFile,
    type Order,
    PaperworkPages,
    choicesOf,
    filterOf,
    isBare,
    paperworkPath,
    sorted,
    tableOf,
  } from "./paperwork-list.ts";
  import { saveBlob } from "./save.ts";
  import { TYPING_DELAY } from "./search.ts";
  import { filesTexts } from "./texts/files.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { lettersTexts } from "./texts/letters.ts";
  import { paperworkTexts } from "./texts/paperwork.ts";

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
  const { places } = filesTexts();
  const { loading: opening, unread } = frameTexts();
  const { fields, title } = paperworkTexts();
  const t = lettersTexts();

  /** Hub saves a table only where the host offers `saveText`; a browser always downloads it. */
  const saveText = untrack(() => {
    const objects = ctx.objects;
    return objects.saveText === undefined
      ? undefined
      : objects.saveText.bind(objects);
  });
  const offersDownload = untrack(
    () => !ctx.objects.save || saveText !== undefined,
  );

  let choices = $state.raw<Awaited<ReturnType<typeof choicesOf>>>({
    years: [],
    bare: false,
  });
  let pages = $state.raw<PaperworkPages>();
  /** What `pages` held when it last changed. */
  let shown =
    $state.raw<Pick<PaperworkPages, "rows" | "more" | "cut" | "whole">>();
  let problem = $state.raw<ProblemError | null>(null);
  let loading = $state(true);
  let moreFailed = $state(false);
  let order = $state.raw<Order | null>(null);
  let saving = $state(false);
  let words = $state(untrack(() => filter.words));
  let sent = untrack(() => filter.words);
  /** Bumped to read the same filter again. */
  let attempt = $state(0);

  /** The letter that **Add details** was selected on. */
  let describing = $state.raw<PaperworkFile>();
  onDestroy(
    onNoted(() => {
      // Reading again would lose the person's place in the list.
      if (!describing) attempt += 1;
    }),
  );
  $effect(() => {
    // Back and forward change the words as well.
    if (filter.words !== sent) words = sent = filter.words;
  });

  const year = $derived(filter.year);
  const asked = $derived(filter.words);
  const bare = $derived(filter.bare);
  let last = untrack(() => filter.words);
  $effect(() => {
    if (attempt < 0) return;
    const run = new AbortController();
    const typed = asked !== last;
    last = asked;
    const next = new PaperworkPages(
      ctx.api,
      { year, words: asked, bare },
      AbortSignal.any([signal, run.signal]),
    );
    loading = true;
    const timer = setTimeout(
      () => void first(next, run.signal),
      typed ? TYPING_DELAY : 0,
    );
    return () => {
      clearTimeout(timer);
      run.abort();
    };
  });
  $effect(() => {
    if (attempt < 0) return;
    choicesOf(ctx.api, signal).then(
      (all) => {
        choices = all;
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
      if (
        next.filter.year !== pages?.filter.year ||
        next.filter.words !== pages.filter.words ||
        next.filter.bare !== pages.filter.bare
      )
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
      problem = toProblem(error, unread);
    }
    loading = false;
  }

  /** The next page while it is read: the table and the form may both ask for it. */
  let reading: Promise<void> | undefined;
  function more(): Promise<void> {
    return (reading ??= readMore().finally(() => {
      reading = undefined;
    }));
  }
  async function readMore(): Promise<void> {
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

  const listed = $derived(
    order && shown
      ? sorted(shown.rows, order, formats.collator)
      : (shown?.rows ?? []),
  );
  /** What got details here leaves the filter at once. */
  const rows = $derived(bare ? listed.filter(isBare) : listed);
  /** Whether the rows are those of the filter, not of the one before it. */
  const current = $derived(
    pages?.filter.year === year &&
      pages.filter.words === asked &&
      pages.filter.bare === bare,
  );
  const filtered = $derived(year !== "" || asked.trim() !== "");
  /** Search learns of a year that was just saved a moment later. */
  const datesHere = $derived(
    listed.flatMap(({ paperwork: { document_date: day } }) =>
      day ? [day.slice(0, 4)] : [],
    ),
  );
  const options = $derived([
    { value: "", label: t.allYears },
    ...[...new Set([...(year ? [year] : []), ...choices.years, ...datesHere])]
      .sort((a, b) => b.localeCompare(a))
      .map((value) => ({ value, label: value })),
  ]);
  const columns = $derived<TableColumn<PaperworkFile>[]>(
    (
      [
        { id: "name", header: t.name, priority: 1, render: ({ name }) => name },
        {
          id: "supplier",
          header: fields.sender,
          render: ({ paperwork }) => paperwork.supplier ?? "",
        },
        {
          id: "date",
          header: fields.date,
          render: ({ paperwork: { document_date: day } }) =>
            day ? showDay(day, locale) : "",
        },
        {
          id: "amount",
          header: fields.amount,
          align: "end",
          render: ({ paperwork: { amount_minor: amount, currency } }) =>
            amount != null && currency
              ? showAmount(amount, currency, locale)
              : "",
        },
      ] satisfies TableColumn<PaperworkFile>[]
    ).map((column) => ({ ...column, sortable: shown?.whole === true })),
  );

  /** The next letter without details below the one with `id`, from pages not shown yet as well. */
  async function letterAfter(id: string): Promise<PaperworkFile | undefined> {
    for (;;) {
      const at = listed.findIndex((row) => row.id === id);
      const next = listed.slice(at + 1).find(isBare);
      if (next || !shown?.more) return next;
      // Another filter is being read, for example after Back.
      if (loading && !reading) throw new Error("The list changed");
      await more();
      if (moreFailed) throw new Error("The rest of the list could not be read");
    }
  }
  let list: HTMLElement | undefined = $state();
  /** The button that opened the form may have left the list with its letter. */
  async function described(id: string): Promise<void> {
    describing = undefined;
    // Search learns of it a moment later.
    if (!asked && !year && !shown?.more && !listed.some(isBare))
      choices = { ...choices, bare: false };
    await tick();
    const at = listed.findIndex((row) => row.id === id);
    let next = listed.slice(at).find(isBare);
    if (!next && shown?.more) {
      list?.focus();
      next = await letterAfter(id).catch(() => undefined);
      await tick();
      // The person went on meanwhile.
      if (document.activeElement !== list) return;
    }
    next ??= listed.find(isBare);
    const button =
      next && list?.querySelector<HTMLElement>(`[data-letter="${next.id}"]`);
    (
      button ??
      list?.querySelector<HTMLElement>("[data-done]") ??
      list
    )?.focus();
  }
  function onsaved(id: string, values: Paperwork): void {
    if (!pages) return;
    pages.note(id, values);
    take(pages);
  }

  async function tableFor(wanted: Filter, by: Order | null): Promise<string> {
    const [all, spaces] = await Promise.all([
      new PaperworkPages(ctx.api, wanted, signal).all(),
      readSpaces(),
    ]);
    return await tableOf(
      ctx,
      by ? sorted(all, by, formats.collator) : all,
      spaces,
      places,
      t.head,
      signal,
    );
  }

  async function download(): Promise<void> {
    if (saving) return;
    saving = true;
    // The person may choose another year or order while this runs.
    const [wanted, by] = [filter, order];
    const name = `${t.file(wanted.year)}.csv`;
    const status = { readFailed: false };
    const make = async (): Promise<string> => {
      try {
        return await tableFor(wanted, by);
      } catch (error) {
        status.readFailed = true;
        throw error;
      }
    };
    try {
      if (saveText) {
        await saveText({ name, type: "text/csv", text: make });
      } else {
        saveBlob(
          new Blob([await make()], { type: "text/csv;charset=utf-8" }),
          name,
        );
      }
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      const code =
        typeof error === "object" && error !== null && "code" in error
          ? error.code
          : undefined;
      ctx.toast(
        status.readFailed
          ? t.notSaved
          : code === "too-large"
            ? t.tooLarge(wanted.year !== "")
            : t.couldNotSave,
        { kind: "error" },
      );
    } finally {
      saving = false;
    }
  }
</script>

<div
  class="paperwork"
  role="group"
  aria-label={title}
  tabindex="-1"
  bind:this={list}
>
  <div class="filter">
    <Select
      label={t.year}
      {options}
      value={year}
      onchange={(value: string) => {
        onfilter({ year: value, words: asked, bare: false });
      }}
    />
    {#if choices.bare || bare}
      <div class="bare">
        <Checkbox
          label={t.bare}
          checked={bare}
          onchange={(on: boolean) => {
            // A letter without a date belongs to no year.
            onfilter({ year: on ? "" : year, words: asked, bare: on });
          }}
        />
      </div>
    {/if}
    <div class="words">
      <TextField
        label={t.search}
        type="search"
        placeholder={t.example}
        autocomplete="off"
        bind:value={words}
        oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
          sent = event.currentTarget.value;
          onfilter({ year, words: sent, bare });
        }}
      />
    </div>
    {#if offersDownload}
      <Button
        loading={saving}
        disabled={problem !== null || !current || rows.length === 0}
        onclick={() => void download()}
      >
        {t.download}
      </Button>
    {:else}
      <p class="hint">{t.inBrowser}</p>
    {/if}
  </div>
  <p class="cut" role="status">
    {#if shown?.cut}
      {t.cut(BEST, offersDownload, year !== "")}
    {/if}
  </p>
  {#if problem}
    <ProblemView {problem} onretry={retry} />
    {#if problem.type === "about:blank"}
      <div class="center"><Button onclick={retry}>{t.tryAgain}</Button></div>
    {/if}
  {:else if !shown}
    <div class="center"><Spinner label={opening} /></div>
  {:else if rows.length === 0 && !loading && !shown.more}
    {#if bare && !asked.trim()}
      <div data-done tabindex="-1">
        <EmptyState
          icon="check"
          title={t.done.title}
          description={t.done.about}
        />
      </div>
    {:else if filtered || bare}
      <EmptyState
        icon="search"
        title={t.nothing.title}
        description={t.nothing.about}
      />
    {:else}
      <EmptyState
        icon="file-text"
        title={t.none.title}
        description={t.none.about}
      />
    {/if}
  {:else}
    <Table
      label={title}
      {columns}
      {rows}
      sort={order}
      onSortChange={(next: TableSort) => {
        order = next && {
          column: next.column as Column,
          direction: next.direction,
        };
      }}
      {loading}
      hasMore={shown.more && !moreFailed}
      onLoadMore={() => void more()}
      actionHeader={rows.some(isBare) ? t.actions : t.folder}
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
        <span class="actions">
          <IconButton
            label={t.inFolder(row.name)}
            icon="folder"
            onclick={() => {
              onfolder(row);
            }}
          />
          {#if isBare(row)}
            <Button
              size="sm"
              aria-label={t.describeNamed(row.name)}
              data-letter={row.id}
              onclick={() => {
                describing = row;
              }}
            >
              {t.describe}
            </Button>
          {/if}
        </span>
      {/snippet}
    </Table>
    {#if moreFailed}
      <div class="center">
        <p role="alert">{t.restFailed}</p>
        <Button onclick={() => void more()}>{t.tryAgain}</Button>
      </div>
    {/if}
  {/if}
</div>
{#if describing}
  <DescribeLetters
    {ctx}
    first={describing}
    {letterAfter}
    {onsaved}
    onclose={(id: string) => void described(id)}
  />
{/if}

<style>
  .paperwork {
    block-size: 100%;
    overflow-y: auto;
    padding: var(--space-3);
  }
  .paperwork:focus,
  [data-done]:focus {
    outline: none;
  }
  .filter {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: var(--space-3);
  }
  .bare {
    display: grid;
    align-items: center;
    min-block-size: var(--space-10);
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
    /* A long name breaks before it widens the list. */
    overflow-wrap: anywhere;
    margin-inline-start: calc(-1 * var(--space-4));
  }
  .name > :global(.button) {
    justify-content: flex-start;
    text-align: start;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    white-space: nowrap;
  }
  .center {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    padding: var(--space-4);
  }
</style>
