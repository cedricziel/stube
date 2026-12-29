/**
 * Shows a note as a page while it is written: signs are hidden except where the cursor is
 * (notes-daily-use design D6). Everything here only decorates; the text stays as typed.
 */
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { type EditorState, type Extension, Prec, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import type { SyntaxNode, SyntaxNodeRef } from "@lezer/common";
import { Checkbox } from "@stube/ui";
import { mount, unmount } from "svelte";
import { addressOf } from "../address.ts";
import type { NoteLink } from "../note-marks.ts";
import { keyOf } from "../notes/tree.ts";
import { inLink, noteLinkOf, propertiesOf } from "./grammar.ts";

interface Span {
  readonly from: number;
  readonly to: number;
}

export interface Page {
  /** Whether a link leads to a note the reader may open. */
  known: (link: NoteLink) => boolean;
  /** The person ticked the box whose sign stands at `at`. */
  tick: (at: number, done: boolean) => void;
}

/** Where signs show: the selection while the note has the focus, and not while a press selects. */
interface Look {
  readonly focused: boolean;
  readonly pressed: boolean;
  readonly at: readonly Span[];
}
const focus = StateEffect.define<boolean>();
const press = StateEffect.define<boolean>();
const look = StateField.define<Look>({
  create: () => ({ focused: false, pressed: false, at: [] }),
  update(value, { effects, state, docChanged, selection, changes }) {
    let { focused, pressed } = value;
    for (const effect of effects) {
      if (effect.is(focus)) focused = effect.value;
      if (effect.is(press)) pressed = effect.value;
    }
    if (focused === value.focused && pressed === value.pressed && !docChanged && !selection) return value;
    // The text under the pointer must not move between press and release.
    const at = pressed
      ? value.at.map(({ from, to }) => ({
          from: changes.mapPos(from, -1),
          to: changes.mapPos(to, 1),
        }))
      : focused
        ? state.selection.ranges.map(({ from, to }) => ({ from, to }))
        : [];
    return { focused, pressed, at };
  },
});

class Words extends WidgetType {
  readonly #words: string;
  readonly #kind: string;
  constructor(words: string, kind: string) {
    super();
    this.#words = words;
    this.#kind = kind;
  }
  override eq(other: Words): boolean {
    return other.#words === this.#words && other.#kind === this.#kind;
  }
  override toDOM(): HTMLElement {
    const el = document.createElement("span");
    el.className = this.#kind;
    el.textContent = this.#words;
    return el;
  }
  override ignoreEvent(): boolean {
    return false;
  }
}

const boxes = new WeakMap<HTMLElement, Record<string, unknown>>();

class Box extends WidgetType {
  readonly #done: boolean;
  readonly #label: string;
  readonly #page: Page;
  constructor(done: boolean, label: string, page: Page) {
    super();
    this.#done = done;
    this.#label = label;
    this.#page = page;
  }
  override eq(other: Box): boolean {
    return other.#done === this.#done && other.#label === this.#label;
  }
  override toDOM(view: EditorView): HTMLElement {
    const el = document.createElement("span");
    el.className = "tick";
    const box = mount(Checkbox, {
      target: el,
      props: {
        label: this.#label,
        hideLabel: true,
        checked: this.#done,
        onchange: (done: boolean) => {
          const from = view.posAtDOM(el);
          const sign = /\[[ xX]\]/.exec(
            view.state.doc.lineAt(from).text.slice(from - view.state.doc.lineAt(from).from),
          );
          if (sign) this.#page.tick(from + sign.index + 1, done);
        },
      },
    });
    boxes.set(el, box);
    // The note keeps the focus, and a phone its keyboard.
    el.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    return el;
  }
  override destroy(el: HTMLElement): void {
    const box = boxes.get(el);
    if (box) void unmount(box);
  }
}

const hidden = Decoration.replace({});
const signs = Decoration.mark({ class: "sign" });
const mark = {
  StrongEmphasis: Decoration.mark({ class: "strong" }),
  Emphasis: Decoration.mark({ class: "em" }),
  Strikethrough: Decoration.mark({ class: "del" }),
  InlineCode: Decoration.mark({ class: "code" }),
} as Record<string, Decoration>;
const linked = Decoration.mark({ class: "link" });
const missing = Decoration.mark({
  class: "link missing",
  attributes: { title: "No note with this name yet" },
});
const tagged = Decoration.mark({ class: "tag" });

/** The page has its own title, so the note's first level is the second. */
const levelOf = (name: string): number | undefined => {
  const level = /^(?:ATX|Setext)Heading(\d)$/.exec(name)?.[1];
  return level === undefined ? undefined : Math.min(6, Number(level) + 1);
};

/** The words of `node` up to `end`, without its signs and the addresses behind the words of links. */
function wordsIn(state: EditorState, node: (Span & Pick<SyntaxNode, "cursor">) | null, end = node?.to ?? 0): string {
  let words = "";
  let at = node?.from ?? 0;
  node?.cursor().iterate(({ name, from, to }) => {
    if (from >= end || !(/Mark(?:er)?$/.test(name) || (name === "URL" && state.sliceDoc(from - 2, from) === "](")))
      return;
    words += state.sliceDoc(at, Math.max(at, from));
    at = Math.max(at, to);
  });
  return (words + state.sliceDoc(at, end))
    .replace(/\[\[|\]\]/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

export type Target =
  /** `poses` when the words of the link name another address. */
  | {
      readonly is: "address";
      readonly href: string;
      readonly says: string;
      readonly poses: boolean;
    }
  | { readonly is: "note"; readonly link: NoteLink }
  | { readonly is: "tag"; readonly tag: string };

/** Where the link `node` leads. */
function targetOf(state: EditorState, node: SyntaxNodeRef): Target | undefined {
  const text = state.sliceDoc(node.from, node.to);
  if (node.name === "Tag") return { is: "tag", tag: text.slice(1) };
  if (node.name === "NoteLink") {
    const link = noteLinkOf(text);
    return link && !link.embed ? { is: "note", link } : undefined;
  }
  // The words of a link may hold an address as well. Where it leads stands after them.
  const close = node.name === "Link" ? node.node.getChildren("LinkMark")[1] : undefined;
  const url = node.name === "URL" ? node : node.node.getChildren("URL").find(({ from }) => from >= (close?.to ?? 0));
  if (!url) return undefined;
  const typed = state
    .sliceDoc(url.from, url.to)
    .replace(/^<|>$/g, "")
    .replace(/\\([!-/:-@[-`{-~])/g, "$1");
  const bare = node.name === "Link" ? typed : typed.replace(/^www\./i, "https://www.");
  const found = addressOf(node.name !== "Link" && /^[^:/\s]+@/.test(bare) ? `mailto:${bare}` : bare);
  if (typeof found === "string") return undefined;
  const words = close ? wordsIn(state, node.node, close.from) : "";
  return { is: "address", ...found, poses: posesAs(words, found.says) };
}

const ADDRESS = /(?:[\p{L}\p{N}_.+-]+@)?(?:(?:[\p{L}\p{N}_-]+\.)+\p{L}{2,}|\d{1,3}(?:\.\d{1,3}){3})/gu;
/** Whether `words` hold an address that is not `real`. */
export function posesAs(words: string, real: string): boolean {
  const same = (one: string): string =>
    one
      .toLowerCase()
      .replace(/^www\./, "")
      .replace(/:\d+$/, "");
  const seen = words
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .replace(/[。｡]/g, ".");
  return (seen.match(ADDRESS) ?? []).some((one) => same(one) !== same(real));
}

const LINKS = new Set(["Link", "Autolink", "URL", "NoteLink", "Tag"]);

/** The link at `at`, with its place. */
export function linkAt(state: EditorState, at: number): (Span & { readonly target: Target }) | undefined {
  if (at <= topOf(state)) return undefined;
  let found: (Span & { target: Target }) | undefined;
  syntaxTree(state).iterate({
    from: at,
    to: at,
    enter: (node) => {
      if (found || /^(?:Image|LinkReference)$/.test(node.name)) return false;
      if (!LINKS.has(node.name)) return undefined;
      const target = targetOf(state, node);
      if (target) found = { from: node.from, to: node.to, target };
      return false;
    },
  });
  return found;
}

/** The place of the heading that says `wanted`. */
export function headingAt(state: EditorState, wanted: string): number | undefined {
  let found: number | undefined;
  (ensureSyntaxTree(state, state.doc.length, 500) ?? syntaxTree(state)).iterate({
    enter: ({ name, node }) => {
      if (found !== undefined) return false;
      if (levelOf(name) && keyOf(wordsIn(state, node)) === keyOf(wanted)) found = node.from;
      return undefined;
    },
  });
  return found;
}

/** The end of the properties at the top. */
const topOf = (state: EditorState): number => propertiesOf(state.doc.iterLines());

function decorate(view: EditorView, page: Page): DecorationSet {
  const { state } = view;
  const { doc } = state;
  const { at: shown } = state.field(look);
  const out: Range<Decoration>[] = [];
  const touched = (from: number, to: number): boolean => shown.some((one) => one.from <= to && one.to >= from);
  /** Before the text of a line, the cursor touches a sign only when it is in or before it. */
  const before = (from: number, to: number): boolean => shown.some((one) => one.from < to && one.to >= from);
  const hide = (from: number, to: number): void => {
    if (to > from) out.push(hidden.range(from, to));
  };
  const sign = (from: number, to: number, show: boolean): void => {
    if (show) out.push(signs.range(from, to));
    else hide(from, to);
  };
  const line = (at: number, spec: string, attributes?: Record<string, string>): void => {
    out.push(Decoration.line({ class: spec, ...(attributes && { attributes }) }).range(at));
  };
  /** Each line of `node` that is in view. */
  const lines = (node: Span, view: Span, each: (from: number, to: number) => void): void => {
    for (let at = Math.max(node.from, view.from); at <= Math.min(node.to, view.to);) {
      const one = doc.lineAt(at);
      each(one.from, one.to);
      at = one.to + 1;
    }
  };

  const top = topOf(state);
  for (const seen of view.visibleRanges) {
    const range = {
      from: doc.lineAt(seen.from).from,
      to: doc.lineAt(seen.to).to,
    };
    /** How deep each line stands in lists. */
    const depth = new Map<number, number>();
    const markers = new Set<number>();
    const tasks = new Set<number>();
    const blocks = new Set<number>();
    let deep = 0;
    if (top)
      lines({ from: 0, to: top }, range, (at) => {
        line(at, "block");
      });

    syntaxTree(state).iterate({
      ...range,
      leave: ({ name }) => {
        if (name === "ListItem") deep -= 1;
      },
      enter: (ref) => {
        const { name, from, to } = ref;
        if (name === "ListItem") {
          deep += 1;
          lines(ref, range, (at) => depth.set(at, deep));
        }
        if (to <= top || (from < top && name !== "Document")) return;
        const level = levelOf(name);
        if (level) {
          const last = doc.lineAt(to).from;
          const show = touched(doc.lineAt(from).from, doc.lineAt(to).to);
          lines(ref, range, (at) => {
            const under = name.startsWith("Setext") && at === last;
            if (under && !show) line(at, "fence");
            else
              line(at, `h${String(level)}`, {
                role: "heading",
                "aria-level": String(level),
              });
          });
          for (const one of ref.node.getChildren("HeaderMark")) {
            // Blanks between the sign and the words go with the sign.
            const rest = doc.sliceString(one.to, to);
            const start = one.from > from ? from + doc.sliceString(from, one.from).trimEnd().length : one.from;
            const own = name.startsWith("Setext");
            sign(
              own ? one.from : start,
              one.from === from ? one.to + (/^[ \t]*/.exec(rest)?.[0].length ?? 0) : one.to,
              show,
            );
          }
          return;
        }
        switch (name) {
          case "StrongEmphasis":
          case "Emphasis":
          case "Strikethrough":
          case "InlineCode": {
            const style = mark[name];
            if (style) out.push(style.range(from, to));
            const show = touched(from, to);
            for (const one of ref.node.getChildren(
              name === "InlineCode" ? "CodeMark" : name === "Strikethrough" ? "StrikethroughMark" : "EmphasisMark",
            ))
              sign(one.from, one.to, show);
            return;
          }
          case "Escape":
            sign(from, from + 1, touched(from, to));
            return;
          case "Link": {
            const target = targetOf(state, ref);
            const ends = ref.node.getChildren("LinkMark");
            const [open, close] = ends;
            // A link that leads nowhere the page goes is shown as typed.
            if (target?.is !== "address" || !open || !close) return;
            const show = touched(from, to);
            if (close.from > open.to)
              out.push(
                Decoration.mark({
                  class: "link",
                  attributes: { title: target.says },
                }).range(open.to, close.from),
              );
            else if (!show) return;
            sign(open.from, open.to, show);
            if (target.poses && !show)
              out.push(
                Decoration.replace({
                  widget: new Words(` (${target.says})`, "sign"),
                }).range(close.from, to),
              );
            else sign(close.from, to, show);
            return;
          }
          case "Image":
          case "LinkReference":
          case "HTMLBlock":
            return false;
          case "Autolink":
          case "URL": {
            if (inLink(ref.node) || ref.node.parent?.name === "Link") return;
            if (targetOf(state, ref)) out.push(linked.range(from, to));
            if (name === "Autolink") {
              const show = touched(from, to);
              for (const one of ref.node.getChildren("LinkMark")) sign(one.from, one.to, show);
            }
            return false;
          }
          case "NoteLink": {
            const target = targetOf(state, ref);
            if (target?.is !== "note" || inLink(ref.node)) return;
            const { link } = target;
            out.push((page.known(link) ? linked : missing).range(from, to));
            const show = touched(from, to);
            const typed = doc.sliceString(from, to);
            const bar = link.text ? typed.indexOf("|") + 1 : 2;
            sign(from, from + bar, show);
            if (!show && !link.text && link.heading) {
              const hash = from + typed.indexOf("#");
              if (link.name) out.push(Decoration.replace({ widget: new Words(" › ", "") }).range(hash, hash + 1));
              else hide(hash, hash + 1);
            }
            sign(to - 2, to, show);
            return;
          }
          case "Tag":
            if (!inLink(ref.node)) out.push(tagged.range(from, to));
            return;
          case "HorizontalRule":
            if (touched(from, to)) out.push(signs.range(from, to));
            else {
              line(doc.lineAt(from).from, "rule");
              hide(from, to);
            }
            return;
          case "FencedCode":
          case "CodeBlock": {
            const show = touched(from, to);
            const fences = ref.node.getChildren("CodeMark");
            const ends = new Set(fences.map((one) => doc.lineAt(one.from).from));
            lines(ref, range, (at, end) => {
              blocks.add(at);
              const fence = ends.has(at);
              line(at, fence && !show ? "block fence" : "block");
              if (fence) sign(at, end, show);
            });
            return false;
          }
          case "ListMark": {
            const start = doc.lineAt(from).from;
            markers.add(start);
            const item = ref.node.parent;
            const task = item?.getChild("Task");
            const marker = task?.getChild("TaskMarker");
            const box = marker && doc.lineAt(marker.from).from === start ? marker : undefined;
            if (box) tasks.add(start);
            const signed = box?.to ?? to;
            const end = signed + (/^[ \t]/.test(doc.sliceString(signed, signed + 1)) ? 1 : 0);
            const text = doc.sliceString(from, to);
            if (before(from, end)) out.push(signs.range(from, end));
            else
              out.push(
                Decoration.replace({
                  widget: box
                    ? new Box(
                        /x/i.test(doc.sliceString(box.from, box.to)),
                        wordsIn(state, task ?? null) || "Checkbox",
                        page,
                      )
                    : new Words(/^\d/.test(text) ? text : "•", "marker"),
                }).range(from, end),
              );
            return;
          }
        }
        return;
      },
    });

    for (const [at, deep] of depth) {
      const { from, to, text } = doc.lineAt(at);
      const starts = markers.has(at);
      line(at, tasks.has(at) ? "item task" : starts ? "item" : "item more", {
        style: `--deep: ${String(Math.min(deep, 8))}`,
      });
      const blanks = /^[ \t]*/.exec(text)?.[0].length ?? 0;
      if (blanks && blanks < to - from && !blocks.has(at) && !before(from, from + blanks)) hide(from, from + blanks);
    }
  }
  return Decoration.set(out, true);
}

/** The page view of a note. */
export function live(page: Page): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = decorate(view, page);
      }
      update({ view, state, startState, docChanged, viewportChanged, transactions }: ViewUpdate): void {
        if (
          docChanged ||
          viewportChanged ||
          state.field(look) !== startState.field(look) ||
          syntaxTree(state) !== syntaxTree(startState) ||
          transactions.some(({ effects }) => effects.some((effect) => effect.is(again)))
        )
          this.decorations = decorate(view, page);
      }
    },
    { decorations: (value) => value.decorations },
  );
  return [
    look,
    Prec.high(plugin),
    EditorView.focusChangeEffect.of((_, focused) => focus.of(focused)),
    EditorView.domEventHandlers({
      mousedown(event, view) {
        if (event.button !== 0) return;
        view.dispatch({ effects: press.of(true) });
        const over = new AbortController();
        for (const end of ["mouseup", "dragend", "blur"])
          window.addEventListener(
            end,
            () => {
              over.abort();
              view.dispatch({ effects: press.of(false) });
            },
            { signal: over.signal },
          );
      },
    }),
  ];
}

/** Draws the links again, since the notes they lead to are known now. */
export const again = StateEffect.define();
