<script lang="ts">
  import { history, historyKeymap, standardKeymap } from "@codemirror/commands";
  import {
    deleteMarkupBackward,
    insertNewlineContinueMarkup,
  } from "@codemirror/lang-markdown";
  import { Compartment, Prec } from "@codemirror/state";
  import { EditorView, keymap, placeholder as hint } from "@codemirror/view";
  import { Icon } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import type { NoteLink } from "../note-marks.ts";
  import type { Offer } from "../notes/tree.ts";
  import { placeOf, sourceOf, stateOf } from "./bytes.ts";
  import { markdown } from "./grammar.ts";
  import { again, headingAt, linkAt, live, type Target } from "./live.ts";

  /**
   * A note as one page to write in: its signs show only where the cursor is. The text stays the
   * Markdown it is, byte for byte (notes-daily-use design D6).
   */
  let {
    text = $bindable(),
    label,
    placeholder,
    source = false,
    focused = false,
    find,
    known,
    notes,
    onfollow,
    ontag,
    ontick,
    oninput,
  }: {
    text: string;
    label: string;
    placeholder?: string | undefined;
    /** Shows the Markdown of the whole note. */
    source?: boolean;
    /** Starts with the cursor at the end of the text. */
    focused?: boolean;
    /** Notes for what was typed after `[[`. */
    find: (words: string) => readonly Offer[];
    known: (link: NoteLink) => boolean;
    /** What `known` looks into: another object when that changed. */
    notes?: object | undefined;
    onfollow: (link: NoteLink) => void;
    ontag: (tag: string) => void;
    /** A checkbox was ticked, whose sign stands at `at` in the text. True when it is saved there. */
    ontick: (at: number, done: boolean) => boolean;
    oninput: () => void;
  } = $props();

  const id = $props.id();
  let frame: HTMLElement | undefined = $state();
  let view: EditorView | undefined;
  const look = new Compartment();

  /** What stands between `[[` and the cursor; undefined outside a link. */
  let words = $state<string>();
  let start = 0;
  /** Where the person closed the list, so that it stays closed for this link. */
  let closed = -1;
  let at = $state(0);
  let place = $state.raw<{ x: number; top?: number; bottom?: number }>({
    x: 0,
  });
  const offers = $derived(words === undefined ? [] : find(words));
  /** The link the cursor is in. */
  let target = $state.raw<Target>();
  /** The cursor is where it is because of typing, not because the person put it there. */
  let typing = false;

  const page = {
    known: (link: NoteLink) => known(link),
    tick: (from: number, done: boolean) => {
      if (!view) return;
      kept = ontick(placeOf(view.state, from), done);
      view.dispatch({
        changes: { from, to: from + 1, insert: done ? "x" : " " },
        userEvent: "input.tick",
      });
      kept = false;
    },
  };

  /** The change that is under way is a tick somebody else saves. */
  let kept = false;

  /** Shows the heading that says `wanted`, and starts there. */
  export function goTo(wanted: string): void {
    if (!view) return;
    const at = headingAt(view.state, wanted);
    if (at === undefined) return;
    view.dispatch({
      selection: { anchor: at },
      effects: EditorView.scrollIntoView(at, { y: "start" }),
    });
    // On a phone the focus would bring the keyboard over the text.
    if (!window.matchMedia("(pointer: coarse)").matches) view.focus();
  }

  const extensions = () => [
    history(),
    look.of(source ? [] : live(page)),
    markdown,
    EditorView.lineWrapping,
    EditorView.contentAttributes.of({
      "aria-label": label,
      "aria-autocomplete": "list",
      spellcheck: "true",
      autocorrect: "on",
      autocapitalize: "sentences",
    }),
    hint(placeholder ?? ""),
    Prec.high(keymap.of([{ any: (_, event) => choose(event) }])),
    keymap.of([
      { key: "Enter", run: insertNewlineContinueMarkup },
      { key: "Backspace", run: deleteMarkupBackward },
      ...historyKeymap,
      ...standardKeymap,
    ]),
    EditorView.domEventHandlers({
      mousedown(event, view) {
        if (event.button !== 0 || !(event.metaKey || event.ctrlKey))
          return false;
        const found = view.posAtCoords(event);
        const link = found === null ? undefined : linkAt(view.state, found);
        if (!link) return false;
        // Words that name another address do not lead away before the real one was shown.
        const { target: to } = link;
        if (
          to.is === "address" &&
          to.poses &&
          !(target?.is === "address" && target.href === to.href)
        )
          return false;
        event.preventDefault();
        follow(link.target);
        return true;
      },
    }),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) {
        text = sourceOf(update.state);
        if (!kept) oninput();
      }
      if (update.docChanged) typing = true;
      else if (update.selectionSet) typing = false;
      if (update.docChanged || update.selectionSet || update.focusChanged)
        update.view.requestMeasure({
          key: "note-place",
          read: () => {
            gaze();
          },
        });
    }),
  ];

  onMount(() => {
    view = new EditorView({
      state: stateOf(text, extensions()),
      ...(frame && { parent: frame }),
    });
    if (focused) {
      view.dispatch({ selection: { anchor: view.state.doc.length } });
      view.focus();
    }
    return () => {
      view?.destroy();
      view = undefined;
    };
  });

  // Text from elsewhere: somebody else's change, or a tick that went back.
  $effect(() => {
    const next = text;
    if (!view || next === sourceOf(view.state)) return;
    const caret = view.state.selection.main.head;
    view.setState(untrack(() => stateOf(next, extensions(), caret)));
  });
  $effect(() => {
    const next = source ? [] : live(page);
    view?.dispatch({ effects: look.reconfigure(next) });
  });
  $effect(() => {
    if (notes) view?.dispatch({ effects: again.of(null) });
  });
  // The list belongs to the text, so the text says what is chosen, as a search field does.
  $effect(() => {
    const el = view?.contentDOM;
    if (!el) return;
    if (offers.length) {
      el.setAttribute("aria-controls", `${id}-list`);
      el.setAttribute("aria-activedescendant", `${id}-${String(at)}`);
    } else {
      el.removeAttribute("aria-controls");
      el.removeAttribute("aria-activedescendant");
    }
  });

  /** Finds what the cursor is in: the beginning of a link, or a whole one. */
  function gaze(): void {
    if (!view || !frame) return;
    const { main } = view.state.selection;
    const line = view.state.doc.lineAt(main.head);
    const link =
      main.empty && view.hasFocus && !source
        ? linkAt(view.state, main.head)
        : undefined;
    const typed =
      main.empty && view.hasFocus && (typing || !link)
        ? /(?<!\\)\[\[([^[\]|#]*)$/.exec(
            line.text.slice(0, main.head - line.from),
          )?.[1]
        : undefined;
    target = typed === undefined ? link?.target : undefined;
    if (typed === undefined) {
      words = undefined;
      closed = -1;
    } else {
      const from = main.head - typed.length;
      if (from !== closed) {
        if (typed !== words) at = 0;
        words = typed;
        start = from;
      }
    }
    const from = words === undefined ? link?.from : start;
    if (from !== undefined) locate(from, main.head);
  }

  /** Below the cursor's line, or above it where the window has no room left. */
  function locate(from: number, head: number): void {
    const box = frame?.getBoundingClientRect();
    const near = view?.coordsAtPos(head);
    const first = view?.coordsAtPos(from);
    if (!box || !near || !first) return;
    const x = Math.max(0, Math.min(first.left - box.left, box.width - 280));
    place =
      near.top > window.innerHeight * 0.6
        ? { x, bottom: box.bottom - near.top }
        : { x, top: near.bottom - box.top };
  }

  function take(found: Offer | undefined): void {
    if (!view || !found) return;
    const { head } = view.state.selection.main;
    const ends = view.state.sliceDoc(head, head + 2) === "]]";
    view.focus();
    view.dispatch({
      changes: {
        from: start,
        to: head,
        insert: `${found.name}${ends ? "" : "]]"}`,
      },
      selection: { anchor: start + found.name.length + 2 },
      userEvent: "input.complete",
    });
    words = undefined;
  }

  function choose(event: KeyboardEvent): boolean {
    if (
      !offers.length ||
      event.isComposing ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey
    )
      return false;
    if (event.key === "ArrowDown") at = (at + 1) % offers.length;
    else if (event.key === "ArrowUp")
      at = (at + offers.length - 1) % offers.length;
    else if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey)
      take(offers[at]);
    else if (event.key === "Escape") {
      closed = start;
      words = undefined;
    } else return false;
    return true;
  }

  function follow(to: Target): void {
    if (to.is === "note") onfollow(to.link);
    else if (to.is === "tag") ontag(to.tag);
    else
      Object.assign(document.createElement("a"), {
        href: to.href,
        target: "_blank",
        rel: "noopener noreferrer",
      }).click();
  }
</script>

<div class="writer" class:source bind:this={frame}>
  {#if offers.length || target}
    <div
      class="layer"
      class:list={offers.length > 0}
      style:left="{place.x}px"
      style:top={place.top === undefined ? undefined : `${String(place.top)}px`}
      style:bottom={place.bottom === undefined
        ? undefined
        : `${String(place.bottom)}px`}
    >
      {#if offers.length}
        <div id="{id}-list" role="listbox" aria-label="Notes to link to">
          {#each offers as offer, index (offer.entry.id)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
            <div
              id="{id}-{index}"
              class="offer"
              role="option"
              aria-selected={index === at}
              onpointerdown={(event) => {
                // The note keeps the focus, and a phone its keyboard.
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
      {:else if target}
        {@const to = target}
        <button
          type="button"
          class="open"
          onpointerdown={(event) => {
            event.preventDefault();
          }}
          onclick={() => {
            follow(to);
          }}
        >
          <Icon name={to.is === "tag" ? "search" : "link"} size="sm" />
          <span class="name">
            {to.is === "tag"
              ? `Notes with #${to.tag}`
              : `Open ${to.is === "note" ? to.link.name || (to.link.heading ?? "") : to.says}`}
          </span>
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .writer {
    position: relative;
    justify-self: center;
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    padding: var(--space-4);
    /* Whatever a note holds is drawn inside its own box. */
    isolation: isolate;
    display: grid;
  }
  .writer :global(.cm-editor) {
    outline: none;
  }
  .writer :global(.cm-editor .cm-scroller) {
    font: var(--type-body-touch);
    letter-spacing: var(--type-body-touch-tracking);
    overflow-x: visible;
  }
  .writer.source :global(.cm-editor .cm-scroller) {
    font: var(--type-code);
  }
  .writer :global(.cm-editor .cm-content) {
    padding: 0 0 var(--space-16);
    caret-color: var(--accent);
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .writer :global(.cm-editor .cm-line) {
    padding: 0;
  }
  .writer :global(.cm-editor .cm-placeholder) {
    color: var(--ink-muted);
  }
  .writer :global(.cm-line.h2) {
    font: var(--type-title);
    padding-block-start: var(--space-2);
  }
  .writer :global(.cm-line:is(.h3, .h4, .h5, .h6)) {
    font: var(--type-heading);
    padding-block-start: var(--space-2);
  }
  .writer :global(.cm-line:is(.h2, .h3, .h4, .h5, .h6):first-child) {
    padding-block-start: 0;
  }
  .writer :global(.sign) {
    color: var(--ink-muted);
    font-weight: normal;
  }
  .writer :global(.strong) {
    font-weight: 700;
  }
  .writer :global(.em) {
    font-style: italic;
  }
  .writer :global(.del) {
    text-decoration: line-through;
  }
  .writer :global(:is(.link, .tag)) {
    color: var(--accent);
  }
  .writer :global(.link) {
    text-decoration: underline;
  }
  .writer :global(.missing) {
    color: var(--ink-muted);
    text-decoration-style: dashed;
  }
  .writer :global(:is(.code, .cm-line.block)) {
    font: var(--type-code);
  }
  .writer :global(.code) {
    padding: 0 var(--space-1);
    border-radius: var(--radius-xs);
    background: var(--surface-sunken);
  }
  .writer :global(.cm-line.block) {
    padding-inline: var(--space-3);
    border-inline-start: 2px solid var(--line);
  }
  .writer :global(.cm-line.fence) {
    line-height: var(--space-2);
  }
  .writer :global(.cm-line.rule) {
    background: linear-gradient(var(--line), var(--line)) center / 100% 1px
      no-repeat;
  }
  .writer :global(.cm-line.item) {
    padding-inline-start: calc(var(--deep) * var(--space-6));
    text-indent: calc(-1 * var(--space-6));
  }
  .writer :global(.cm-line.item.more) {
    text-indent: 0;
  }
  .writer :global(.marker),
  .writer :global(.tick) {
    display: inline-block;
    box-sizing: border-box;
    min-inline-size: var(--space-6);
    text-indent: 0;
  }
  .writer :global(.marker) {
    color: var(--ink-muted);
    padding-inline-end: var(--space-1);
  }
  .writer :global(.tick) {
    display: inline-flex;
    align-items: center;
    block-size: 1lh;
    vertical-align: top;
  }
  @media (pointer: coarse) {
    /* Each box keeps the height of a finger to itself. */
    .writer :global(.cm-line.task) {
      min-block-size: var(--touch-target);
    }
  }
  .layer {
    position: absolute;
    z-index: 1;
    max-inline-size: min(100%, 280px);
    padding: var(--space-1);
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
  }
  .layer.list {
    inline-size: 280px;
  }
  .offer,
  .open {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2);
    border-radius: var(--radius-sm);
    cursor: default;
  }
  .open {
    align-items: center;
    justify-content: start;
    gap: var(--space-2);
    box-sizing: border-box;
    max-inline-size: 100%;
    border: 0;
    background: none;
    color: var(--accent);
    font: var(--type-meta);
    cursor: pointer;
  }
  .open:hover,
  .offer[aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .open:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  @media (pointer: coarse) {
    .open {
      min-block-size: var(--touch-target);
    }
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
