<script lang="ts">
  import { Dialog } from "@stube/ui";
  import type { Tree } from "./tree.ts";

  /** Opens a note by typing part of its name. */
  let {
    open = $bindable(),
    tree,
    onopen,
  }: { open: boolean; tree: Tree; onopen: (id: string) => void } = $props();

  const id = $props.id();
  let words = $state("");
  let at = $state(0);
  let list: HTMLElement | undefined = $state();
  const found = $derived(tree.find(words));

  $effect(() => {
    list?.children[at]?.scrollIntoView({ block: "nearest" });
  });

  function choose(note: string | undefined): void {
    if (note === undefined) return;
    open = false;
    onopen(note);
  }

  function onkeydown(event: KeyboardEvent): void {
    // Enter ends a word in an input method before it chooses a note.
    if (event.isComposing || !found.length) return;
    if (event.key === "ArrowDown") at = (at + 1) % found.length;
    else if (event.key === "ArrowUp")
      at = (at + found.length - 1) % found.length;
    else if (event.key === "Enter") choose(found[at]?.entry.id);
    else return;
    event.preventDefault();
  }
</script>

<Dialog bind:open title="Open a note" variant="panel">
  <div class="find">
    <input
      type="text"
      role="combobox"
      placeholder="Type part of a name"
      aria-label="Name of the note"
      aria-controls="{id}-list"
      aria-expanded={found.length > 0}
      aria-autocomplete="list"
      aria-activedescendant={found.length ? `${id}-${String(at)}` : undefined}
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
      role="listbox"
      aria-label="Notes"
    >
      {#each found as note, index (note.entry.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
        <div
          id="{id}-{index}"
          class="note"
          role="option"
          aria-selected={index === at}
          onclick={() => {
            choose(note.entry.id);
          }}
        >
          <span class="name">{note.title}</span>
          {#if note.where}<span class="where">{note.where}</span>{/if}
        </div>
      {/each}
    </div>
    <p class="none" role="status">
      {#if !found.length}{words.trim()
          ? `No note with “${words.trim()}” in its name.`
          : "No notes yet."}{/if}
    </p>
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
  .list:empty,
  .none:empty {
    display: none;
  }
  .note {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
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
  .none {
    margin: 0;
    padding: var(--space-4);
    color: var(--ink-muted);
  }
</style>
