<script lang="ts">
  import { history, historyKeymap, standardKeymap } from "@codemirror/commands";
  import {
    deleteMarkupBackward,
    insertNewlineContinueMarkup,
  } from "@codemirror/lang-markdown";
  import {
    Compartment,
    EditorState,
    Prec,
    type StateCommand,
  } from "@codemirror/state";
  import {
    dropCursor,
    EditorView,
    keymap,
    placeholder as hint,
  } from "@codemirror/view";
  import { Icon, IconButton } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import type { PathLink } from "../address.ts";
  import type { NoteLink } from "../note-marks.ts";
  import {
    type Adding,
    type Coming,
    insertion,
  } from "../notes/adding.svelte.ts";
  import type { Offer } from "../notes/tree.ts";
  import { placeOf, sourceOf, stateOf, towards } from "./bytes.ts";
  import { markdown } from "./grammar.ts";
  import { block, cell, edge, indent, link, toggle } from "./commands.ts";
  import { comingTo, filesOf, other, seatOf } from "./coming.ts";
  import { once } from "./late.ts";
  import {
    again,
    headingAt,
    linkAt,
    live,
    type Page,
    pressing,
    type Target,
  } from "./live.ts";
  import { noteTexts } from "../texts/note.ts";
  import { type Asked, askedAt, menuFor } from "./menu.ts";

  interface Choice {
    readonly key: string;
    readonly title: string;
    readonly where?: string | undefined;
    readonly take: () => void;
  }

  /**
   * A note as one page to write in: its signs show only where the cursor is. The text stays the
   * Markdown it is, byte for byte (notes-daily-use design D6).
   */
  let {
    text = $bindable(),
    label,
    placeholder,
    source = false,
    titled = false,
    focused = false,
    readonly = false,
    find,
    findPicture,
    picture = () => undefined,
    known = () => true,
    notes,
    onfollow,
    ontag,
    ontick = () => false,
    adding,
    onpictures,
    oninput,
  }: {
    text: string;
    label: string;
    placeholder?: string | undefined;
    /** Shows the Markdown of the whole note. */
    source?: boolean;
    /** The first line is the title of the page. */
    titled?: boolean;
    /** Starts with the cursor at the end of the text. */
    focused?: boolean;
    /** Shows the text, which nobody can change for now. */
    readonly?: boolean;
    /** Notes for what was typed after `[[`. Unset where no other notes are known. */
    find?: (words: string) => readonly Offer[];
    /** The same for pictures, after `![[`. */
    findPicture?: (words: string) => readonly Offer[];
    /** Where a picture is that the person may see: by its name, or by its address from the note. */
    picture?: Page["picture"];
    known?: (link: NoteLink) => boolean;
    /** What `known` and `picture` look into: another object when that changed. */
    notes?: object | undefined;
    onfollow?: (link: NoteLink | PathLink) => void;
    ontag?: (tag: string) => void;
    /** A checkbox was ticked, whose sign stands at `at` in the text. True when it is saved there. */
    ontick?: (at: number, done: boolean) => boolean;
    /** The pictures on their way into the note. */
    adding?: Adding | undefined;
    /** The person adds files at `at` in the text. `own` when nothing stands behind it in its line. */
    onpictures?: (files: readonly File[], at: number, own: boolean) => void;
    oninput?: () => void;
  } = $props();

  const { write: t, view: read } = noteTexts();
  const id = $props.id();
  let frame: HTMLElement | undefined = $state();
  let view: EditorView | undefined;
  let chooser: HTMLInputElement | undefined = $state();
  /** The person put the cursor somewhere. */
  let placed = false;
  const look = new Compartment();
  const lock = new Compartment();
  const called = new Compartment();
  const calledBy = (name: string) =>
    EditorView.contentAttributes.of({ "aria-label": name });
  /** Still a place to be in, as a text field is that cannot be changed for now. */
  const locked = (now: boolean) =>
    now
      ? [
          EditorState.readOnly.of(true),
          EditorState.changeFilter.of(() => false),
          EditorView.contentAttributes.of({ "aria-readonly": "true" }),
        ]
      : [];

  /** The height of the whole menu, and of two entries: with less room than that there is none. */
  const LIST = 344;
  const LEAST = 84;
  const GAP = 4;

  /** What was typed so far to ask for a note, a picture or a command. */
  let asked = $state.raw<Asked>();
  /** Where the person closed the list, so that it stays closed there. */
  let closed = -1;
  let at = $state(0);
  let place = $state.raw<{
    x: number;
    room: number;
    top?: number;
    bottom?: number;
  }>({
    x: 0,
    room: Infinity,
  });
  const roomy = $derived(place.room >= LEAST);
  /** Pictures are asked for, with room to say that there is none. */
  const pictures = $derived(
    findPicture !== undefined && asked?.what === "picture" && roomy,
  );
  const choices = $derived.by((): readonly Choice[] => {
    if (!asked || !roomy) return [];
    if (asked.what === "note") return (find?.(asked.words) ?? []).map(named);
    if (asked.what === "picture")
      return [
        ...(findPicture?.(asked.words) ?? []).map(named),
        ...(onpictures
          ? [{ key: "choose", title: t.fromDevice, take: chosen }]
          : []),
      ];
    return menuFor(asked.words, find !== undefined, t).map(
      ({ title, says, command }) => ({
        key: title,
        title,
        where: says,
        take: () => {
          run(command);
        },
      }),
    );
  });
  /** Where the bar for a selection stands. */
  let over = $state.raw<{ x: number; y: number }>();
  let focusedNow = $state(false);
  const touch = window.matchMedia("(pointer: coarse)").matches;
  const size = touch ? "lg" : "md";
  /** The link the cursor is in. */
  let target = $state.raw<Target>();
  /** The cursor is where it is because of typing, not because the person put it there. */
  let typing = false;

  const page: Page = {
    get titled() {
      return titled;
    },
    missing: read.missing,
    known: (link: NoteLink) => known(link),
    picture: (what: Parameters<Page["picture"]>[0]) => picture(what),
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

  /** The change that is under way is not for this page to save. */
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

  /** Somebody writes in the first line with words, or has not begun it yet. */
  export function onFirstLine(): boolean {
    if (!view?.hasFocus) return false;
    const { doc, selection } = view.state;
    const above = doc.sliceString(0, doc.lineAt(selection.main.head).from);
    return !above.replace(/!\[\[[^\]]*\]\]/g, "").trim();
  }

  /** Puts the link to a picture where it was added. */
  export function insertPicture(coming: Coming, link: string): void {
    if (!view) return;
    const { state } = view;
    const at = seatOf(state, coming.at);
    const line = state.doc.lineAt(at);
    const insert = insertion(
      link,
      coming.own,
      state.sliceDoc(line.from, at),
      state.sliceDoc(at),
    );
    const { main } = state.selection;
    view.dispatch({
      changes: { from: at, insert },
      ...(main.empty &&
        main.head === at && { selection: { anchor: at + insert.length } }),
      userEvent: "input.picture",
    });
    adding?.moved(
      coming,
      placeOf(view.state, at + insert.length) - coming.at,
      true,
    );
  }

  /** Adds `files` at the place `at` in the editor, or where the person writes. */
  export function addFiles(files: readonly File[], to = here()): void {
    if (!view || !files.length) return;
    const at = Math.min(to, view.state.doc.length);
    const { doc } = view.state;
    onpictures?.(
      files,
      placeOf(view.state, at),
      !doc.sliceString(at, doc.lineAt(at).to).trim(),
    );
  }

  /** Lets the person choose pictures of this device. */
  export function choosePictures(): void {
    chooser?.click();
  }

  /** Where the person writes, or the end of a note nobody wrote in yet. */
  const here = (): number =>
    (placed ? view?.state.selection.main.head : view?.state.doc.length) ?? 0;

  /** Takes what was typed to ask for a picture away, and lets the person choose one. */
  function chosen(): void {
    if (view && asked)
      view.dispatch({
        changes: { from: asked.from - 3, to: view.state.selection.main.head },
        userEvent: "input.menu",
      });
    choosePictures();
  }

  const incoming = () => {
    const pictures = untrack(() => adding);
    return pictures ? [comingTo(pictures), dropCursor()] : [];
  };
  const extensions = () => [
    history(),
    once(),
    look.of(source ? [] : live(page)),
    lock.of(locked(readonly)),
    incoming(),
    called.of(calledBy(label)),
    markdown,
    EditorView.lineWrapping,
    // The bar above the keyboard covers no line one writes in. In a low window there is none.
    EditorView.scrollMargins.of(() =>
      touch && !frame?.closest("[data-low]") ? { bottom: 64 } : null,
    ),
    EditorView.contentAttributes.of({
      "aria-autocomplete": "list",
      spellcheck: "true",
      autocorrect: "on",
      autocapitalize: "sentences",
    }),
    hint(placeholder ?? ""),
    Prec.high(keymap.of([{ any: (_, event) => choose(event) }])),
    keymap.of([
      { key: "Enter", run: cell("below") },
      { key: "Enter", run: insertNewlineContinueMarkup },
      { key: "Tab", run: cell("next"), shift: cell("before") },
      { key: "Tab", run: indent("in"), shift: indent("out") },
      { key: "Backspace", run: edge("before") },
      { key: "Backspace", run: deleteMarkupBackward },
      { key: "Delete", run: edge("after") },
      { key: "Mod-b", run: toggle("StrongEmphasis") },
      { key: "Mod-i", run: toggle("Emphasis") },
      { key: "Mod-k", run: link },
      ...historyKeymap,
      ...standardKeymap,
    ]),
    EditorView.domEventHandlers({
      focus() {
        placed = true;
      },
      paste(event) {
        const files = onpictures ? filesOf(event.clipboardData) : [];
        if (!files.length) return false;
        event.preventDefault();
        addFiles(files);
        return true;
      },
      dragover(event) {
        if (onpictures && event.dataTransfer?.types.includes("Files"))
          event.preventDefault();
        return false;
      },
      drop(event, view) {
        const files = onpictures ? filesOf(event.dataTransfer) : [];
        if (!files.length) return false;
        event.preventDefault();
        addFiles(files, view.posAtCoords(event) ?? view.state.doc.length);
        return true;
      },
      mousedown(event, view) {
        if (event.button !== 0 || !(event.metaKey || event.ctrlKey))
          return false;
        const found = view.posAtCoords(event);
        const link = found === null ? undefined : linkAt(view.state, found);
        if (!link || !leads(link.target)) return false;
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
        if (!kept) oninput?.();
      }
      if (update.docChanged) typing = true;
      else if (update.selectionSet) typing = false;
      if (
        update.docChanged ||
        update.selectionSet ||
        update.focusChanged ||
        pressing(update.state) !== pressing(update.startState)
      )
        gaze();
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
    // The keyboard takes its room after the focus came, and turning the phone changes it.
    const seen = touch ? window.visualViewport : null;
    const keep = (): void => {
      if (view?.hasFocus)
        view.dispatch({
          effects: EditorView.scrollIntoView(view.state.selection.main.head),
        });
      if (asked) gaze();
    };
    seen?.addEventListener("resize", keep);
    // In a low window, a message above the text takes the room of the line one writes in.
    const room = new ResizeObserver(() => {
      if (frame?.closest("[data-low]")) keep();
    });
    if (touch && frame?.parentElement) room.observe(frame.parentElement);
    // The list moves with the text, and so does the room it has.
    const moved = (event?: Event): void => {
      const list =
        event?.target instanceof Element && event.target.closest(".layer");
      if (asked && !list) gaze();
    };
    const root = frame?.getRootNode();
    // Above the line, the list hangs from the end of the page, which grows and shrinks.
    const grown = new ResizeObserver(() => {
      moved();
    });
    if (frame) grown.observe(frame);
    root?.addEventListener("scroll", moved, { capture: true, passive: true });
    return () => {
      root?.removeEventListener("scroll", moved, { capture: true });
      seen?.removeEventListener("resize", keep);
      room.disconnect();
      grown.disconnect();
      view?.destroy();
      view = undefined;
    };
  });

  // Text from elsewhere: somebody else's change, or a tick that went back.
  $effect(() => {
    const next = text;
    if (!view || next === sourceOf(view.state)) return;
    const change = towards(view.state, next);
    if (change) {
      kept = true;
      view.dispatch(change);
      kept = false;
      return;
    }
    const caret = view.state.selection.main.head;
    view.setState(untrack(() => stateOf(next, extensions(), caret)));
  });
  $effect(() => {
    const next = source ? [] : live(page);
    view?.dispatch({ effects: look.reconfigure(next) });
  });
  $effect(() => {
    view?.dispatch({ effects: called.reconfigure(calledBy(label)) });
  });
  $effect(() => {
    view?.dispatch({ effects: lock.reconfigure(locked(readonly)) });
  });
  $effect(() => {
    view?.dispatch({ effects: again.of({ notes, titled }) });
  });
  $effect(() => {
    view?.dispatch({ effects: other.of(adding?.items ?? []) });
  });
  // The list belongs to the text, so the text says what is chosen, as a search field does.
  $effect(() => {
    const el = view?.contentDOM;
    if (!el) return;
    if (choices.length) {
      el.setAttribute("aria-controls", `${id}-list`);
      el.setAttribute("aria-activedescendant", `${id}-${String(at)}`);
      // Where the list is shorter than its entries, it follows the chosen one.
      const chosen = frame?.querySelector<HTMLElement>(
        `#${CSS.escape(id)}-${String(at)}`,
      );
      const layer = chosen?.closest(".layer");
      if (chosen && layer) {
        // Not `scrollIntoView`, which moves the note as well.
        const row = chosen.getBoundingClientRect();
        const box = layer.getBoundingClientRect();
        if (row.bottom > box.bottom - GAP)
          layer.scrollTop += row.bottom - box.bottom + 2 * GAP;
        else if (row.top < box.top + GAP)
          layer.scrollTop += row.top - box.top - 2 * GAP;
      }
    } else {
      el.removeAttribute("aria-controls");
      el.removeAttribute("aria-activedescendant");
    }
  });

  /** Finds what the cursor is in: the beginning of a link or of a command, or a whole link. */
  function gaze(): void {
    if (!view) return;
    const { state } = view;
    const { main } = state.selection;
    const idle = main.empty && view.hasFocus && !source;
    const link = idle ? linkAt(state, main.head) : undefined;
    const next =
      main.empty && view.hasFocus && (typing || !link)
        ? askedAt(state, typing && !source)
        : undefined;
    target = next || !leads(link?.target) ? undefined : link?.target;
    if (!next) closed = -1;
    if (next?.from === closed) asked = undefined;
    else {
      const other = next?.words !== asked?.words || next?.what !== asked?.what;
      if (other) at = 0;
      // The same question again leaves the list where a finger scrolled it.
      if (other || next?.from !== asked?.from) asked = next;
    }
    focusedNow = view.hasFocus;
    const from = asked?.from ?? link?.from;
    view.requestMeasure({
      key: "note-place",
      read: (now) => {
        const { main } = now.state.selection;
        if (from !== undefined) locate(from, main.head);
        const chosen =
          !main.empty && now.hasFocus && !pressing(now.state) && !source;
        over = chosen && !touch ? above(main.from, main.to) : undefined;
      },
    });
  }

  /** Whether there is a way to go there from here. */
  const leads = (to: Target | undefined): boolean =>
    to?.is === "note" || to?.is === "path"
      ? onfollow !== undefined
      : to?.is !== "tag" || ontag !== undefined;

  /** What is seen of the text, between what stands above it and the keyboard or the bar. */
  function sight(): { top: number; bottom: number } {
    let top = 0;
    let bottom = window.visualViewport?.height ?? window.innerHeight;
    for (let el = frame?.parentElement; el; el = el.parentElement)
      if (getComputedStyle(el).overflowY !== "visible") {
        const box = el.getBoundingClientRect();
        top = Math.max(top, box.top);
        bottom = Math.min(bottom, box.bottom);
        break;
      }
    const bar = touch ? frame?.querySelector<HTMLElement>(".bar") : null;
    return { top, bottom: bottom - (bar?.offsetHeight ?? 0) };
  }

  /** Below the cursor's line, or above it where that has more room for a list. */
  function locate(from: number, head: number): void {
    const box = frame?.getBoundingClientRect();
    const near = view?.coordsAtPos(head);
    const first = view?.coordsAtPos(from);
    if (!box || !near || !first) return;
    const x = Math.max(0, Math.min(first.left - box.left, box.width - 280));
    const seen = sight();
    const over = near.top - seen.top - GAP;
    const under = seen.bottom - near.bottom - GAP;
    place =
      under < LIST && over > under
        ? { x, room: over, bottom: box.bottom - near.top }
        : { x, room: under, top: near.bottom - box.top };
  }

  /** The place over a selection, or under it at the top of the window. */
  function above(from: number, to: number): { x: number; y: number } {
    const box = frame?.getBoundingClientRect();
    const first = view?.coordsAtPos(from, 1);
    const last = view?.coordsAtPos(to, -1);
    if (!box || !first || !last) return { x: 0, y: 0 };
    const x = Math.max(0, Math.min(first.left - box.left, box.width - 160));
    return first.top < 120
      ? { x, y: last.bottom - box.top + 4 }
      : { x, y: first.top - box.top - 48 };
  }

  /** Puts `text` in place of what was asked with. */
  function complete(text: string): void {
    if (!view || !asked) return;
    const { head } = view.state.selection.main;
    view.dispatch({
      changes: { from: asked.from, to: head, insert: text },
      selection: { anchor: asked.from + text.length },
      userEvent: "input.complete",
    });
  }

  const named = (offer: Offer): Choice => ({
    key: offer.entry.id,
    title: offer.title,
    where: offer.where,
    take: () => {
      const head = view?.state.selection.main.head ?? 0;
      const ends = view?.state.sliceDoc(head, head + 2) === "]]";
      complete(`${offer.name}${ends ? "" : "]]"}`);
      if (ends)
        view?.dispatch({
          selection: { anchor: view.state.selection.main.head + 2 },
        });
    },
  });

  /** Takes the typed command away and does it, as one step to undo. */
  function run(command: StateCommand): void {
    if (!view || !asked) return;
    const without = view.state.update({
      changes: { from: asked.from - 1, to: view.state.selection.main.head },
    });
    command({
      state: without.state,
      dispatch: ({ changes, selection }) =>
        view?.dispatch({
          changes: without.changes.compose(changes),
          ...(selection && { selection }),
          userEvent: "input.menu",
          scrollIntoView: true,
        }),
    });
  }

  function take(choice: Choice | undefined): void {
    if (!view || !choice) return;
    view.focus();
    choice.take();
  }

  function choose(event: KeyboardEvent): boolean {
    if (
      !choices.length ||
      event.isComposing ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey
    )
      return false;
    if (event.key === "ArrowDown") at = (at + 1) % choices.length;
    else if (event.key === "ArrowUp")
      at = (at + choices.length - 1) % choices.length;
    else if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey)
      take(choices[at]);
    else if (event.key === "Escape") {
      closed = asked?.from ?? -1;
      asked = undefined;
    } else return false;
    return true;
  }

  const does = (command: StateCommand) => () => {
    if (view) command(view);
  };

  function follow(to: Target): void {
    if (to.is === "note") onfollow?.(to.link);
    else if (to.is === "path") onfollow?.(to.to);
    else if (to.is === "tag") ontag?.(to.tag);
    else
      Object.assign(document.createElement("a"), {
        href: to.href,
        target: "_blank",
        rel: "noopener noreferrer",
      }).click();
  }
</script>

<div class={["writer", { source }]} bind:this={frame}>
  {#if choices.length > 0 || target !== undefined || pictures}
    <div
      class={["layer", { list: asked !== undefined }]}
      style:left="{place.x}px"
      style:top={place.top === undefined ? undefined : `${String(place.top)}px`}
      style:bottom={place.bottom === undefined
        ? undefined
        : `${String(place.bottom)}px`}
      style:max-block-size={asked && `${String(place.room)}px`}
    >
      {#if choices.length}
        <div
          id="{id}-list"
          role="listbox"
          aria-label={t.offers[asked?.what ?? "command"]}
        >
          {#each choices as choice, index (choice.key)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
            <div
              id="{id}-{index}"
              class="offer"
              role="option"
              aria-selected={index === at}
              onmousedown={(event) => {
                // The note keeps the focus, and a phone its keyboard.
                event.preventDefault();
              }}
              onclick={() => {
                take(choice);
              }}
            >
              <span class="name">{choice.title}</span>
              {#if choice.where}<span class="where">{choice.where}</span>{/if}
            </div>
          {/each}
        </div>
      {:else if pictures}
        <p class="none">
          {t.noPicture}
        </p>
      {:else if target}
        {const to = $derived(target)}
        <button
          type="button"
          class="open"
          onmousedown={(event) => {
            event.preventDefault();
          }}
          onclick={() => {
            follow(to);
          }}
        >
          <Icon name={to.is === "tag" ? "search" : "link"} size="sm" />
          <span class="name">
            {to.is === "tag"
              ? t.tagged(to.tag)
              : t.open(
                  to.is === "note"
                    ? to.link.name || (to.link.heading ?? "")
                    : to.says,
                )}
          </span>
        </button>
      {/if}
    </div>
  {/if}
  {#if over !== undefined || (touch && focusedNow && !source)}
    <div
      class={["bar", { over: over !== undefined }]}
      role="toolbar"
      aria-label={t.format}
      tabindex="-1"
      style:left={over && `${String(over.x)}px`}
      style:top={over && `${String(over.y)}px`}
      onmousedown={(event) => {
        event.preventDefault();
      }}
    >
      {#if !over}
        <IconButton
          {size}
          label={t.heading}
          icon="file-text"
          onclick={does(block("heading"))}
        >
          {#snippet face()}<span class="letter">
              {t.signs.heading}
            </span>{/snippet}
        </IconButton>
        <IconButton
          {size}
          label={t.list}
          icon="list"
          onclick={does(block("list"))}
        />
        <IconButton
          {size}
          label={t.checkbox}
          icon="check"
          onclick={does(block("checkbox"))}
        />
      {/if}
      <IconButton
        {size}
        label={t.bold}
        icon="file-text"
        tip={t.tip(t.bold, "B")}
        onclick={does(toggle("StrongEmphasis"))}
      >
        {#snippet face()}<span class="letter">{t.signs.bold}</span>{/snippet}
      </IconButton>
      <IconButton
        {size}
        label={t.italic}
        icon="file-text"
        tip={t.tip(t.italic, "I")}
        onclick={does(toggle("Emphasis"))}
      >
        {#snippet face()}<span class="letter slant">
            {t.signs.italic}
          </span>{/snippet}
      </IconButton>
      <IconButton
        {size}
        label={t.link}
        tip={t.tip(t.link, "K")}
        icon="link"
        onclick={does(link)}
      />
      {#if !over && onpictures}
        <IconButton
          {size}
          label={t.picture}
          icon="photos"
          onclick={choosePictures}
        />
      {/if}
    </div>
  {/if}
</div>
{#if onpictures}
  <input
    bind:this={chooser}
    type="file"
    accept="image/*"
    multiple
    hidden
    aria-label={t.toAdd}
    onchange={(event) => {
      const files = [...(event.currentTarget.files ?? [])];
      event.currentTarget.value = "";
      view?.focus();
      addFiles(files);
    }}
  />
{/if}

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
    grid-template-rows: 1fr auto;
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
  /* A long word in large letters breaks where a reader expects it. */
  .writer :global(.cm-line:is(.title, .h2, .h3, .h4, .h5, .h6)) {
    hyphens: auto;
  }
  .writer :global(.cm-line.title) {
    font: var(--type-display);
    letter-spacing: var(--type-display-tracking);
  }
  .writer :global(.cm-line.title .cm-placeholder) {
    font-weight: 400;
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
  .writer :global(.cm-line.quote) {
    padding-inline-start: var(--space-3);
    border-inline-start: 2px solid var(--line-strong);
    color: var(--ink-muted);
  }
  /* The rows of a table stand beside each other, so the browser makes one table of them. */
  .writer :global(.cm-line.row) {
    display: table-row;
  }
  .writer :global(.cell) {
    display: table-cell;
    min-inline-size: var(--space-8);
    padding: var(--space-1) var(--space-3) var(--space-1) 0;
    border-block-end: 1px solid var(--line);
    vertical-align: top;
  }
  .writer :global(.row.head .cell) {
    font-weight: 600;
  }
  .writer :global(.cell.center) {
    text-align: center;
  }
  .writer :global(.cell.right) {
    text-align: end;
  }
  .writer :global(.cm-line.ruler) {
    display: table-row;
  }
  .writer :global(.cm-line.ruler.gone) {
    font-size: 0;
    line-height: 0;
  }
  .writer :global(.picture img) {
    max-inline-size: 100%;
    border-radius: var(--radius-sm);
    vertical-align: bottom;
  }
  .writer :global(.cm-dropCursor) {
    border-color: var(--accent);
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
      padding-inline-start: calc(var(--deep) * var(--space-6) + var(--space-2));
      text-indent: calc(-1 * var(--space-8));
    }
    /* No part of an item's words lies in the box's own room. */
    .writer :global(.tick) {
      min-inline-size: var(--space-8);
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
    box-sizing: border-box;
    inline-size: 280px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .none {
    margin: 0;
    padding: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .bar {
    position: sticky;
    /* The editor puts itself behind everything else in the box. */
    order: 1;
    inset-block-end: 0;
    z-index: 1;
    display: flex;
    justify-content: space-around;
    /* From edge to edge: seven buttons do not fit beside the padding of a small phone. */
    margin-inline: calc(-1 * var(--space-4));
    border-block-start: 1px solid var(--line);
    background: var(--surface);
  }
  :global([data-low]) .bar:not(.over) {
    display: none;
  }
  .bar.over {
    position: absolute;
    inset-block-end: auto;
    margin-inline: 0;
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
  }
  .letter {
    font: var(--type-heading);
  }
  .slant {
    font-style: italic;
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
