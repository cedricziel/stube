<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { type InText, searchText } from "./in-text.ts";
  import { type Tree, titleOf } from "./tree.ts";

  /** Opens a note by typing part of its name, or words of its text. */
  let {
    open = $bindable(),
    api,
    book,
    tree,
    onopen,
  }: {
    open: boolean;
    api: ApiAccess;
    book: string;
    tree: Tree;
    onopen: (id: string) => void;
  } = $props();

  /** How long the typing rests before the text is searched. */
  const REST_MS = 250;

  const id = $props.id();
  let words = $state("");
  let at = $state(0);
  let list: HTMLElement | undefined = $state();
  /** What the text search says about `sought`, or that it failed. */
  let inText = $state.raw<InText | "failed">();
  let tries = $state(0);

  const sought = $derived(words.trim());
  const named = $derived(tree.find(words));
  const answer = $derived(typeof inText === "object" ? inText : undefined);
  /** Only notes of the list, and none that its name found already. */
  const texts = $derived(
    (answer?.matches ?? []).flatMap(({ id, pieces }) => {
      const entry = tree.get(id);
      if (entry?.kind !== "file" || named.some((one) => one.entry.id === id))
        return [];
      return [
        { id, title: titleOf(entry.name), where: tree.where(id), pieces },
      ];
    }),
  );
  const ids = $derived([
    ...named.map(({ entry }) => entry.id),
    ...texts.map(({ id }) => id),
  ]);

  const said = $derived.by(() => {
    if (!sought) return named.length ? "" : "No notes yet.";
    if (inText === "failed")
      return "The text of the notes could not be searched.";
    if (answer?.truncated)
      return texts.length
        ? "Only the best matches are shown. Add a word to find others."
        : "There may be more notes with these words. Add a word to find them.";
    if (ids.length) return "";
    return answer
      ? `No note with “${sought}” in its name or text.`
      : "Searching the text…";
  });

  /** New with each change of the words and each new try. */
  const query = $derived({ asked: sought, tries });

  $effect(() => {
    const { asked } = query;
    inText = undefined;
    if (!asked) return;
    const over = new AbortController();
    const [from, access] = [book, api];
    const rest = setTimeout(() => {
      searchText(access, from, asked, over.signal).then(
        (found) => {
          if (!over.signal.aborted) inText = found;
        },
        () => {
          if (!over.signal.aborted) inText = "failed";
        },
      );
    }, REST_MS);
    return () => {
      clearTimeout(rest);
      over.abort();
    };
  });

  $effect(() => {
    const options = list?.querySelectorAll('[role="option"]');
    options?.[at]?.scrollIntoView({ block: "nearest" });
  });

  function choose(note: string | undefined): void {
    if (note === undefined) return;
    open = false;
    onopen(note);
  }

  function onkeydown(event: KeyboardEvent): void {
    // Enter ends a word in an input method before it chooses a note.
    if (event.isComposing || !ids.length) return;
    if (event.key === "ArrowDown") at = (at + 1) % ids.length;
    else if (event.key === "ArrowUp") at = (at + ids.length - 1) % ids.length;
    else if (event.key === "Enter") choose(ids[at]);
    else return;
    event.preventDefault();
  }
</script>

{#snippet option(
  index: number,
  note: string,
  title: string,
  where: string,
  pieces?: InText["matches"][number]["pieces"],
)}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
  <div
    id="{id}-{index}"
    class="note"
    role="option"
    aria-selected={index === at}
    onclick={() => {
      choose(note);
    }}
  >
    <span class="name">{title}</span>
    {#if where}<span class="where">{where}</span>{/if}
    {#if pieces}
      <span class="text">
        {#each pieces as { text, found }, n (n)}{#if found}<mark>
              {text}
            </mark>{:else}{text}{/if}{/each}
      </span>
    {/if}
  </div>
{/snippet}

<Dialog bind:open title="Open a note" variant="panel">
  <div class="find">
    <input
      type="text"
      role="combobox"
      placeholder="Name or words in the text"
      aria-label="Name of the note or words in its text"
      aria-controls="{id}-list"
      aria-expanded={ids.length > 0}
      aria-autocomplete="list"
      aria-activedescendant={ids.length ? `${id}-${String(at)}` : undefined}
      autocomplete="off"
      spellcheck="false"
      bind:value={words}
      oninput={() => {
        at = 0;
      }}
      {onkeydown}
    />
    <div
      bind:this={list}
      id="{id}-list"
      class="list"
      class:empty={!ids.length}
      role="listbox"
      aria-label="Notes"
    >
      {#each named as { entry, title, where }, index (entry.id)}
        {@render option(index, entry.id, title, where)}
      {/each}
      {#if texts.length}
        <div role="group" aria-labelledby="{id}-text">
          <p id="{id}-text" role="presentation">In the text</p>
          {#each texts as note, index (note.id)}
            {@render option(
              named.length + index,
              note.id,
              note.title,
              note.where,
              note.pieces,
            )}
          {/each}
        </div>
      {/if}
    </div>
    <div class="said" class:silent={!said}>
      <p role="status">{said}</p>
      {#if inText === "failed"}
        <Button
          size="sm"
          onclick={() => {
            tries += 1;
          }}
        >
          Try again
        </Button>
      {/if}
    </div>
  </div>
</Dialog>

<style>
  .find {
    display: flex;
    flex-direction: column;
    max-block-size: min(28rem, 70dvh);
  }
  input {
    box-sizing: border-box;
    flex: none;
    inline-size: 100%;
    block-size: var(--control-lg);
    padding-inline: var(--space-4);
    border: 0;
    border-block-end: 1px solid var(--line);
    background: none;
    color: var(--ink);
    font: var(--type-body-touch);
  }
  input:focus-visible {
    outline: none;
    box-shadow: inset 0 calc(-1 * var(--space-1) / 2) 0 var(--accent);
  }
  .list {
    overflow-y: auto;
    padding: var(--space-2);
  }
  .empty {
    display: none;
  }
  p {
    margin: 0;
  }
  .list p {
    padding: var(--space-3) var(--space-3) var(--space-1);
    color: var(--ink-muted);
    font: var(--type-label);
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 0 var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    cursor: default;
  }
  .note:hover {
    background: var(--surface-hover);
  }
  .note[aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .name,
  .where {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .where {
    flex: 0 1 auto;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .text {
    display: -webkit-box;
    flex: 1 0 100%;
    overflow: hidden;
    overflow-wrap: anywhere;
    color: var(--ink-muted);
    font: var(--type-meta);
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  mark {
    background: none;
    color: var(--ink);
    font-weight: 700;
  }
  /* Never hidden, or a screen reader misses the first thing it says. */
  .said {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 0 var(--space-4);
    color: var(--ink-muted);
  }
  .said:not(.silent) {
    padding-block: var(--space-4);
  }
</style>
