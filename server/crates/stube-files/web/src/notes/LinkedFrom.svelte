<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { onMount } from "svelte";
  import { type Linked, linkedFrom } from "./api.ts";
  import { type Tree, titleOf } from "./tree.ts";
  import { noteTexts } from "../texts/note.ts";

  /** The notes that link to a note. It takes no room while there are none. */
  let {
    api,
    id,
    tree,
    onopen,
  }: {
    api: ApiAccess;
    id: string;
    /** Another tree means that something in the notebook changed. */
    tree: Tree | undefined;
    onopen: (id: string) => void;
  } = $props();

  /** A note saved just before this one was opened is read by the server within seconds. */
  const AGAIN_MS = 4000;
  const t = noteTexts();
  const stop = new AbortController();
  const heading = $props.id();
  let linked = $state.raw<Linked>();
  const notes = $derived(
    (linked?.linked_from ?? []).map((note) => ({
      id: note.id,
      title: titleOf(note.name),
      where: (tree?.above(note.id) ?? [])
        .map((folder) => folder.name)
        .reverse()
        .join(" / "),
    })),
  );

  async function read(): Promise<void> {
    // The note itself is there without this list, so a failure only leaves it as it was.
    linked = await linkedFrom(api, id, stop.signal).catch(() => linked);
  }
  $effect(() => {
    if (tree) void read();
  });
  onMount(() => {
    const again = setTimeout(() => void read(), AGAIN_MS);
    return () => {
      clearTimeout(again);
      stop.abort();
    };
  });
</script>

{#if notes.length}
  <section aria-labelledby={heading}>
    <h2 id={heading}>{t.linked.title}</h2>
    <ul>
      {#each notes as note (note.id)}
        <li>
          <button
            type="button"
            role="link"
            onclick={() => {
              onopen(note.id);
            }}
          >
            {note.title}
          </button>
          {#if note.where}<span>{note.where}</span>{/if}
        </li>
      {/each}
    </ul>
    {#if linked?.truncated}<p>{t.linked.more}</p>{/if}
  </section>
{/if}

<style>
  section {
    box-sizing: border-box;
    justify-self: center;
    inline-size: min(100%, 45rem);
    padding: var(--space-4);
  }
  h2 {
    margin: 0 0 var(--space-1);
    padding-block-start: var(--space-4);
    border-block-start: 1px solid var(--line);
    color: var(--ink-muted);
    font: var(--type-label);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }
  button {
    min-block-size: var(--control-md);
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent-ink);
    font: var(--type-body);
    text-align: start;
    cursor: pointer;
  }
  button:hover {
    text-decoration: underline;
  }
  button:focus-visible {
    outline: none;
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  span,
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
