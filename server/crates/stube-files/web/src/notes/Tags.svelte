<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { notesTexts } from "../texts/notes.ts";
  import { IconButton } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { type Tag, listTags, listTagged } from "./api.ts";
  import Folders from "./Folders.svelte";
  import type { Tree } from "./tree.ts";

  /** The tags of a notebook, or the notes that hold one. It takes no room without tags. */
  let {
    api,
    book,
    tree,
    current,
    onopen,
    tag = $bindable(),
  }: {
    api: ApiAccess;
    book: string;
    /** Another tree means that something in the notebook changed. */
    tree: Tree;
    /** The open note. */
    current: string | undefined;
    onopen: (id: string) => void;
    /** The tag whose notes are listed. */
    tag: string | undefined;
  } = $props();

  const t = notesTexts();

  /** The server reads a saved note within seconds. */
  const AGAIN_MS = 4000;
  const stop = new AbortController();
  const heading = $props.id();
  let tags = $state.raw<readonly Tag[]>([]);
  let found = $state.raw<{ tag: string; ids: ReadonlySet<string> }>();
  const rows = $derived(
    found && found.tag === tag ? tree.only(found.ids) : undefined,
  );

  /** The folders are there without the tags, so a failure only leaves them as they were. */
  async function read(): Promise<void> {
    tags = await listTags(api, book, stop.signal).catch(() => tags);
  }
  async function look(wanted: string): Promise<void> {
    const ids = await listTagged(api, book, wanted, stop.signal).catch(
      () => undefined,
    );
    if (tag === wanted && ids) found = { tag: wanted, ids };
  }
  const refresh = (): Promise<void> => (tag === undefined ? read() : look(tag));
  $effect(() => {
    if (tree.empty) return;
    void refresh();
    const again = setTimeout(() => void refresh(), AGAIN_MS);
    return () => {
      clearTimeout(again);
    };
  });
  onDestroy(() => {
    stop.abort();
  });
</script>

{#if tag !== undefined}
  <section class="notes" aria-labelledby={heading}>
    <header>
      <h2 id={heading}>#{tag}</h2>
      <IconButton
        label={t.tags.all}
        icon="close"
        size="sm"
        onclick={() => {
          tag = undefined;
        }}
      />
    </header>
    {#if rows?.length}
      <div class="list">
        <Folders
          label={t.tags.with(tag)}
          {rows}
          {current}
          {onopen}
          ontoggle={() => undefined}
        />
      </div>
    {:else if rows}
      <p>{t.tags.none}</p>
    {/if}
  </section>
{:else if tags.length}
  <section class="tags" aria-labelledby={heading}>
    <h2 id={heading}>{t.tags.title}</h2>
    <ul>
      {#each tags as one (one.tag)}
        <li>
          <button
            type="button"
            aria-label={t.tags.one(one.tag, one.notes)}
            onclick={() => {
              tag = one.tag;
            }}
          >
            #{one.tag} <span>{one.notes}</span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .notes {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-block-size: 0;
  }
  .list {
    flex: 1;
    min-block-size: 0;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-inline: var(--space-4) var(--space-2);
  }
  h2 {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font: var(--type-label);
  }
  p {
    margin: 0;
    padding: var(--space-2) var(--space-4);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .tags {
    flex: none;
    max-block-size: 30%;
    overflow-y: auto;
    padding: var(--space-3) var(--space-4);
    border-block-start: 1px solid var(--line);
  }
  .tags h2 {
    color: var(--ink-muted);
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  button {
    min-block-size: var(--control-sm);
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: var(--type-body);
    cursor: pointer;
  }
  button:hover {
    color: var(--accent-ink);
  }
  button:focus-visible {
    outline: none;
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  span {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
