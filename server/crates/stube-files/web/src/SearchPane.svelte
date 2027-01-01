<script lang="ts">
  import {
    Button,
    EmptyState,
    Icon,
    IconButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { type Formats, iconOf } from "./format.ts";
  import { MIN_CHARS, type Row, type SearchState } from "./search.ts";
  import { filesTexts } from "./texts/files.ts";

  let {
    search,
    formats,
    scope = null,
    onopen,
    onfolder,
    onup,
    onmore,
    onretry,
  }: {
    search: SearchState;
    formats: Formats;
    /** The folder the search is limited to, when it is. */
    scope?: string | null;
    /** Opens a file, or goes into a folder. */
    onopen: (row: Row) => void;
    /** Shows a hit in the folder that holds it. */
    onfolder: (row: Row) => void;
    /** Up from the first hit goes back to the field. */
    onup: () => void;
    onmore: () => void;
    onretry: () => void;
  } = $props();

  const { search: t } = filesTexts();

  /** A count for a screen reader, spoken when the results change. */
  const status = $derived.by(() => {
    if (search.phase === "loading") return t.searching;
    if (search.phase !== "done") return "";
    return t.count(search.rows.length, search.more);
  });

  let list: HTMLElement | undefined = $state();

  /** Up and Down walk the hits like a list; Shift+Enter shows the hit in its folder. */
  function onkeydown(event: KeyboardEvent, row: Row): void {
    if (event.key === "Enter" && event.shiftKey) {
      event.preventDefault();
      if (row.location !== null) onfolder(row);
      return;
    }
    const keys = ["ArrowDown", "ArrowUp", "Home", "End"];
    if (!keys.includes(event.key) || !list) return;
    const buttons = [...list.querySelectorAll<HTMLElement>("[data-open]")];
    const at = buttons.indexOf(event.currentTarget as HTMLElement);
    if (event.key === "ArrowUp" && at === 0) {
      event.preventDefault();
      onup();
      return;
    }
    const to =
      event.key === "Home"
        ? 0
        : event.key === "End"
          ? buttons.length - 1
          : at + (event.key === "ArrowDown" ? 1 : -1);
    const next = buttons[to];
    if (next) {
      event.preventDefault();
      next.focus();
    }
  }
</script>

<div class="pane" aria-busy={search.phase === "loading"}>
  <div class="status" role="status">{status}</div>
  {#if search.phase === "idle"}
    <EmptyState icon="search" title={t.title} description={t.about(scope)} />
  {:else if search.phase === "short"}
    <EmptyState
      icon="search"
      title={t.short}
      description={t.shortAbout(MIN_CHARS)}
    />
  {:else if search.phase === "failed" && search.problem}
    <ProblemView problem={search.problem} {onretry} />
    {#if search.problem.type === "about:blank"}
      <div class="center"><Button onclick={onretry}>{t.tryAgain}</Button></div>
    {/if}
  {:else if search.rows.length === 0}
    {#if search.phase === "loading"}
      <div class="center"><Spinner label={t.searching} /></div>
    {:else}
      <EmptyState
        icon="search"
        title={t.none(search.text)}
        description={search.tryWholeWord
          ? t.noneWord
          : scope !== null
            ? t.noneIn(scope)
            : t.noneAbout}
      />
    {/if}
  {:else}
    <ul
      class={["results", { stale: search.phase === "loading" }]}
      bind:this={list}
      aria-label={t.results}
    >
      {#each search.rows as row (row.id)}
        <li class="result">
          <button
            type="button"
            class="open"
            data-open={row.id}
            onclick={() => {
              onopen(row);
            }}
            onkeydown={(event: KeyboardEvent) => {
              onkeydown(event, row);
            }}
          >
            <Icon name={iconOf({ kind: row.kind, media_type: row.mime })} />
            <span class="text">
              <span class="name">{row.name}</span>
              {#if row.location !== null}
                <span class="detail">{row.location}</span>
              {/if}
              {#if row.text !== ""}
                <span class="detail found">{row.text}</span>
              {/if}
            </span>
            <span class="meta">{formats.date(row.modified_at)}</span>
          </button>
          <IconButton
            label={t.showIn(row.name)}
            icon="folder"
            disabled={row.location === null}
            onclick={() => {
              onfolder(row);
            }}
          />
        </li>
      {/each}
    </ul>
    {#if search.more}
      <div class="center more">
        {#if search.moreFailed}
          <p class="detail">{t.moreUnread}</p>
        {/if}
        <Button
          variant="secondary"
          loading={search.loadingMore}
          onclick={onmore}
        >
          {search.moreFailed ? t.tryAgain : t.more}
        </Button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .pane {
    block-size: 100%;
    overflow-y: auto;
  }

  .status {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .results {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .results.stale {
    opacity: var(--opacity-disabled);
  }

  .result {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-inline: var(--space-2);
    border-block-end: 1px solid var(--line);
  }

  .open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-3);
    min-inline-size: 0;
    min-block-size: var(--touch-target);
    padding: var(--space-2) var(--space-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }

  .open:hover {
    background: var(--surface-hover);
  }

  .open:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .text {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .name,
  .detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail,
  .meta {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }

  .found {
    font-style: italic;
  }

  .meta {
    white-space: nowrap;
  }

  .center {
    display: grid;
    place-items: center;
    gap: var(--space-2);
    padding: var(--space-4);
  }

  .center:not(.more) {
    block-size: 100%;
  }

  /* A narrow window shows the date under no one's name: the place matters more. */
  @container files (inline-size < 560px) or (inline-size < 35rem) {
    .meta {
      display: none;
    }
  }
</style>
