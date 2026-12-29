<script lang="ts">
  import { tick } from "svelte";
  import type { Entry } from "./api.ts";
  import type { Found } from "./tree.ts";

  /** The source of a note in a text field, with note names offered after `[[`. */
  let {
    text = $bindable(),
    label,
    placeholder,
    find,
    nameFor,
    oninput,
  }: {
    text: string;
    label: string;
    placeholder?: string | undefined;
    /** Notes for what was typed after `[[`. */
    find: (words: string) => readonly Found[];
    /** What to write between the brackets to mean this note. */
    nameFor: (entry: Entry) => string;
    oninput: () => void;
  } = $props();

  const id = $props.id();
  const MOST = 6;
  let area: HTMLTextAreaElement | undefined = $state();
  let mark: HTMLElement | undefined = $state();
  /** The text up to the caret, in a hidden copy of the field that breaks its lines alike. */
  let before = $state("");
  let width = $state(0);
  /** What stands between `[[` and the caret; undefined outside a link. */
  let words = $state<string>();
  let start = $state(0);
  /** Where the person closed the list, so that it stays closed for this link. */
  let closed = -1;
  let at = $state(0);
  let place = $state.raw<{ x: number; top?: number; bottom?: number }>({
    x: 0,
  });
  const offers = $derived(
    words === undefined ? [] : find(words).slice(0, MOST),
  );

  export function focus(caret: number): void {
    area?.focus();
    area?.setSelectionRange(caret, caret);
    if (area) area.scrollTop = 0;
  }

  function look(): void {
    if (!area) return;
    const caret = area.selectionStart;
    const line = area.value.slice(
      area.value.lastIndexOf("\n", caret - 1) + 1,
      caret,
    );
    const match =
      area.selectionEnd === caret ? /(?<!\\)\[\[([^[\]|#]*)$/.exec(line) : null;
    const typed = match?.[1];
    if (typed === undefined) {
      words = undefined;
      closed = -1;
      return;
    }
    const from = caret - typed.length;
    if (from === closed) return;
    if (typed !== words) at = 0;
    words = typed;
    start = from;
    void locate(from);
  }

  async function locate(from: number): Promise<void> {
    if (!area) return;
    width = area.clientWidth;
    before = area.value.slice(0, from);
    await tick();
    if (!mark) return;
    const top = mark.offsetTop - area.scrollTop;
    // Below the line, or above it where the lower half has no room.
    const above = top > area.clientHeight / 2;
    place = {
      x: Math.max(0, Math.min(mark.offsetLeft, width - 280)),
      ...(above
        ? { bottom: area.clientHeight - top }
        : { top: top + mark.offsetHeight }),
    };
    before = "";
  }

  /** Puts `text` in as if it was typed, which keeps the undo steps of the field. */
  function insertText(text: string): boolean {
    // eslint-disable-next-line @typescript-eslint/no-deprecated, @typescript-eslint/no-unnecessary-condition -- nothing else keeps them, and it may be missing one day
    return document.execCommand?.("insertText", false, text) ?? false;
  }

  function take(found: Found | undefined): void {
    if (!area || !found) return;
    const caret = area.selectionStart;
    const after = area.value.slice(caret);
    const name = nameFor(found.entry);
    const ends = after.startsWith("]]");
    area.focus();
    area.setSelectionRange(start, caret);
    const insert = `${name}${ends ? "" : "]]"}`;
    if (!insertText(insert)) area.setRangeText(insert, start, caret, "end");
    if (ends)
      area.setSelectionRange(start + name.length + 2, start + name.length + 2);
    text = area.value;
    words = undefined;
    oninput();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (
      !offers.length ||
      event.isComposing ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey
    )
      return;
    if (event.key === "ArrowDown") at = (at + 1) % offers.length;
    else if (event.key === "ArrowUp")
      at = (at + offers.length - 1) % offers.length;
    else if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey)
      take(offers[at]);
    else if (event.key === "Escape") {
      closed = start;
      words = undefined;
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<div class="editor">
  <!-- Suggestions belong to the text field, so it says what is chosen, as a search field does. -->
  <textarea
    bind:this={area}
    bind:value={text}
    aria-label={label}
    aria-autocomplete="list"
    aria-controls={offers.length ? `${id}-list` : undefined}
    aria-activedescendant={offers.length ? `${id}-${String(at)}` : undefined}
    {placeholder}
    spellcheck="true"
    {onkeydown}
    oninput={() => {
      oninput();
      look();
    }}
    onkeyup={(event) => {
      if (/^(?:Arrow(?:Left|Right)|Home|End)$/.test(event.key)) look();
    }}
    onclick={look}
    onscroll={() => {
      words = undefined;
    }}
    onblur={() => {
      words = undefined;
    }}></textarea>
  <div class="mirror" style:inline-size="{width}px" aria-hidden="true">
    {before}<span bind:this={mark}>&#8203;</span>
  </div>
  {#if offers.length}
    <div
      class="offers"
      id="{id}-list"
      role="listbox"
      aria-label="Notes to link to"
      style:left="{place.x}px"
      style:top={place.top === undefined ? undefined : `${String(place.top)}px`}
      style:bottom={place.bottom === undefined
        ? undefined
        : `${String(place.bottom)}px`}
    >
      {#each offers as offer, index (offer.entry.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
        <div
          id="{id}-{index}"
          class="offer"
          role="option"
          aria-selected={index === at}
          onpointerdown={(event) => {
            // The field keeps the focus, and a phone its keyboard.
            event.preventDefault();
          }}
          onclick={() => {
            take(offer);
          }}
        >
          <span class="name">{offer.title}</span>
          {#if offer.where}<span class="where">{offer.where}</span>{/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .editor {
    position: relative;
    justify-self: center;
    inline-size: min(100%, 45rem);
    min-block-size: 0;
    block-size: 100%;
  }
  textarea,
  .mirror {
    box-sizing: border-box;
    inline-size: 100%;
    margin: 0;
    padding: var(--space-4);
    border: 0;
    font: var(--type-body-touch);
    letter-spacing: var(--type-body-touch-tracking);
    white-space: pre-wrap;
    overflow-wrap: break-word;
  }
  textarea {
    display: block;
    block-size: 100%;
    background: none;
    color: var(--ink);
    resize: none;
  }
  textarea:focus-visible {
    outline: none;
  }
  .mirror {
    position: absolute;
    inset: 0 0 auto;
    visibility: hidden;
    pointer-events: none;
  }
  .offers {
    position: absolute;
    z-index: 1;
    inline-size: 280px;
    max-inline-size: 100%;
    padding: var(--space-1);
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
  }
  .offer {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2);
    border-radius: var(--radius-sm);
    cursor: default;
  }
  .offer[aria-selected="true"] {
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
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
