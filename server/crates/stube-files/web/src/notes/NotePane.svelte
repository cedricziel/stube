<script module lang="ts">
  /** The links whose heading was gone to. A pane made again for the same one does not go again. */
  const arrived = new WeakSet();
</script>

<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    aboveKeyboard,
    Button,
    EmptyState,
    IconButton,
    type MenuItem,
    MenuButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { fileContentUrl } from "../api.ts";
  import { Asking } from "../asking.svelte.ts";
  import { type MayLeave, inTime } from "../leave.ts";
  import LeaveQuestion from "../LeaveQuestion.svelte";
  import { goToHeading } from "../note-heading.ts";
  import { readNote as parse } from "../note-read.ts";
  import { type Base, exact, readNote, saveCopy } from "../note-save.ts";
  import {
    type Failure as TickFailure,
    type Read,
    Ticks,
  } from "../note-tick.ts";
  import { type NotePart, holdsPicture } from "../note-parts.ts";
  import NoteView from "../NoteView.svelte";
  import { pictureOf } from "../previews.ts";
  import {
    type Coming,
    isPicture,
    named as pictureNamed,
  } from "./adding.svelte.ts";
  import { type Entry, listNotes } from "./api.ts";
  import type { PathLink } from "../address.ts";
  import type { NoteLink } from "../note-marks.ts";
  import { type Desk, type Draft, join } from "./desk.ts";
  import LinkedFrom from "./LinkedFrom.svelte";
  import { dayOf, firstLine, nameOf } from "./names.ts";
  import { Pace } from "./pace.ts";
  import Rename from "./Rename.svelte";
  import Versions from "./Versions.svelte";
  import { Tree, keyOf, titleOf } from "./tree.ts";
  import { noteTexts } from "../texts/note.ts";
  import { notesTexts } from "../texts/notes.ts";

  type Writer = typeof import("../write/Writer.svelte").default;

  /**
   * One note, to write in for those who may, and to read for the others. The window gives each note
   * a pane of its own. Files shows it without a notebook, under a bar of its own.
   */
  let {
    ctx,
    desk,
    id,
    entry,
    book,
    folder,
    who = "",
    shared = false,
    keeps = true,
    read,
    canEdit,
    lost = false,
    tree,
    start = "",
    name,
    within,
    spot,
    onfollow,
    ontag,
    onback,
    onopen = () => undefined,
    onsaved,
    onmove,
    ondelete,
    onclose = () => undefined,
    source = $bindable(false),
  }: {
    ctx: ModuleContext;
    desk: Desk;
    /** Names the text in the desk. */
    id: string;
    /** Unset for a new note until its first save. */
    entry:
      (Omit<Entry, "parent"> & { readonly parent: string | null }) | undefined;
    /** Where a new note goes, and who can see it there. */
    folder: string | null;
    /** The notebook it was opened or started in; unset in Files. */
    book?: string | undefined;
    who?: string;
    /** The note, where it was read before. */
    read?: Read | undefined;
    /** Others can open the notebook too. */
    shared?: boolean;
    /** Text that is not saved outlives the page. */
    keeps?: boolean;
    canEdit: boolean;
    /** The person may no longer open the notebook. */
    lost?: boolean;
    /** The notebook, for the links of the note and the names offered while typing. */
    tree?: Tree | undefined;
    /** What a new note begins with; it is not saved until something is added. */
    start?: string | undefined;
    /** The name of a new note; its first line gives it without one. */
    name?: string | undefined;
    /** The path of a folder in `folder` a new note goes into. */
    within?: string | undefined;
    /** Where a note opens: a new object for each time a link was followed. */
    spot: { readonly heading: string | undefined };
    /** Opens the note that a link names, or starts it. */
    onfollow: (link: NoteLink | PathLink, from: string) => void;
    /** Set where the note takes the place of the folders. */
    onback?: (() => void) | undefined;
    onopen?: (id: string) => void;
    /** Lists the notes with a tag. */
    ontag?: ((tag: string) => void) | undefined;
    /**
     * A save reached the server. `note` is another note that has the text now: a separate file,
     * or the file of a new note, whose pane stays.
     */
    onsaved: (note?: Entry) => void;
    /** Asks for another folder. The text on the page is saved by then. */
    onmove?: ((note: Entry) => void) | undefined;
    /** Puts the note in the trash. The text on the page is saved by then. */
    ondelete?: ((note: Entry) => Promise<void>) | undefined;
    /** The person gave a new note up. */
    onclose?: () => void;
    /** Shows the Markdown of the whole note. */
    source?: boolean;
  } = $props();

  const t = noteTexts();
  const around = notesTexts();
  // A pane keeps its note after it is gone, while a save it started may still finish.
  const noteId = untrack(() => id);

  let phase = $state<"loading" | "ready" | "large" | "binary" | "failed">(
    "loading",
  );
  let problem = $state.raw<ProblemError>();
  let base = $state.raw<Base>();
  let text = $state("");
  let parts = $state.raw<readonly NotePart[] | null>();
  /** The checkboxes of the text shown. */
  let ticks = $state.raw<Ticks>();
  /** The text with its ticks that was typed over. */
  let over = "";
  /** The editor, once it is here; null when it could not be loaded. */
  let Writer = $state.raw<Writer | null>();
  /** The person changed more than checkboxes since the last save. */
  let own = $state(false);
  let saving = $state(false);
  let failure = $state("");
  /** A refused undo waits after a blocked close until the person retries or types. */
  let heldUndo = $state(false);
  /** What was refused may go through later, so it is tried again like a save without an answer. */
  let later = false;
  /** The person can add no file beside this note, so their text can only go to their Home. */
  let alone = $state(false);
  /** The person may not change the note any more. A copy is one of their own. */
  let denied = $state(false);
  let said = $state("");
  /** The last save got no answer. It is tried again without being asked. */
  let offline = $state(false);
  let loud = $state(false);
  let area:
    | {
        goTo: (heading: string) => void;
        onFirstLine: () => boolean;
        insertPicture: (coming: Coming, link: string) => void;
        addFiles: (files: readonly File[], at?: number) => void;
        choosePictures: () => void;
      }
    | undefined = $state();
  let page: HTMLElement | undefined = $state();
  let gone = false;
  /** Files shows the name and what can be done with it above. */
  const bare = untrack(() => book === undefined);
  // The window may show another notebook by the time a text is saved. It must not go there.
  let origin = untrack(() => ({ book: book ?? "", folder, within }));
  /** The file name of a new note, or of a text whose note is not open here any more. */
  let named = $state(untrack(() => name));
  let renaming = $state(false);
  /** The name the person was offered for the file. */
  let suggest = $state<string>();

  /** No file has the text yet. */
  const fresh = $derived(entry === undefined && base === undefined);
  const changed = $derived(
    fresh
      ? text.trim() !== start.trim()
      : own &&
          base !== undefined &&
          (text !== (ticks?.text ?? base.text) ||
            desk.unsettled(noteId, text, base)),
  );
  /** What is on the page, as the desk takes it. */
  const drafted = (): Draft => ({
    book: origin.book,
    parent: entry?.parent ?? origin.folder,
    ...(!entry && { within: origin.within }),
    name: entry?.name ?? named ?? nameOf(text, t.note),
    text,
    base,
  });
  // Taken back after a refusal: what was typed must not come back with the note.
  $effect(() => {
    if (phase !== "ready") return;
    if (fresh) {
      if (changed) desk.typed(noteId, drafted());
      else desk.release(noteId);
      return;
    }
    if (!base) return;
    if (own) desk.typed(noteId, drafted());
    if (saving || ticks?.waiting || desk.unsettled(noteId, text, base)) return;
    if (text === (ticks?.text ?? base.text)) desk.release(noteId, base);
  });
  /** The note is a page to write in. Without its version nothing could be saved. */
  const writing = $derived(
    Writer != null && canEdit && !lost && (fresh || base !== undefined),
  );
  const status = $derived(
    offline && changed
      ? t.status.offline
      : failure && changed
        ? t.status.failed
        : saving || (changed && !fresh)
          ? t.status.saving
          : changed
            ? t.status.notYet
            : said,
  );
  const title = $derived(
    entry ? titleOf(entry.name) : named ? titleOf(named) : t.new,
  );

  const first = $derived(firstLine(text));
  /** The text begins with its title: a heading, or the line that gave the file its name. */
  const begins = $derived(
    first !== undefined &&
      (first.heading ||
        ((canEdit || first.alone) &&
          keyOf(nameOf(first.says)) === keyOf(`${title}.md`))),
  );
  /** The words the page is called by, once they are scrolled away. */
  const heading = $derived(begins && first ? first.says : title);
  /**
   * The file name has a line above the text. It keeps its room while the person writes, so that
   * nothing moves under the cursor when the text gets a title of its own.
   */
  let above = $state(untrack(() => name !== undefined && !begins));
  let inside = $state(false);
  $effect(() => {
    if (phase !== "ready" || inside) return;
    const next = !bare && !begins && !(fresh && !named);
    if (next || !page?.scrollTop) above = next;
  });
  let scrolled = $state(false);
  function onscroll(): void {
    if (!page) return;
    const line = page.querySelector(".name, .cm-line.title, h1");
    scrolled =
      page.scrollTop > 0 &&
      (!line ||
        line.getBoundingClientRect().bottom <=
          page.getBoundingClientRect().top);
  }

  /** The folder the note is in, which its links start from. */
  const place = $derived(entry?.parent ?? folder ?? "");
  const where = $derived(entry ? (tree?.where(entry.id) ?? "") : "");

  // Once for each link: a later change of the text leaves the person where they are.
  $effect(() => {
    if (phase !== "ready" || arrived.has(spot)) return;
    if (!writing && parts === undefined) return;
    arrived.add(spot);
    void tick().then(() => {
      if (!writing) goToHeading(page, spot.heading);
      else if (spot.heading) area?.goTo(spot.heading);
    });
  });

  /** The pictures of the notebook, read when the note shows one. */
  let listed = $state.raw<readonly Entry[]>();
  /** Those added here since. */
  let mine = $state.raw<readonly Entry[]>([]);
  const pictures = $derived(
    book && listed ? new Tree(book, [...listed, ...mine]) : undefined,
  );
  const pictured = $derived(
    writing ? text.includes("![") : parts != null && holdsPicture(parts),
  );
  $effect(() => {
    if (!tree || !book || !pictured) return;
    void listNotes(ctx.api, book, ctx.signal, { show: "pictures" }).then(
      ({ entries }) => {
        listed = entries;
        mine = mine.filter(({ id }) => !entries.some((one) => one.id === id));
      },
      // The note shows the name of a picture that is not there, so it does here.
      () => undefined,
    );
  });
  /** Pictures few browsers can draw, as the server made them; null where it could not. */
  const made = new SvelteMap<string, string | null>();
  const known = $derived({ tree, pictures, made: [...made.values()] });
  function pictureAt(
    what: { readonly name: string } | { readonly path: string },
  ): string | undefined {
    const found =
      "name" in what
        ? pictures?.resolve(what.name, place)
        : pictures?.at(what.path, place);
    if (!found) return undefined;
    return /\.hei[cf]$/i.test(found.name)
      ? madeOf(found)
      : fileContentUrl(ctx.api, found.id, true);
  }
  const making: Record<string, true> = {};
  /** The picture the server makes of `file`, asked for once. */
  function madeOf(file: Entry): string | undefined {
    const { id, modified_at: version } = file;
    if (!making[id]) {
      making[id] = true;
      void pictureOf(ctx.api, { id, version }, leaving.signal).then(
        (blob) => made.set(id, blob && URL.createObjectURL(blob)),
        () => undefined,
      );
    }
    return made.get(id) ?? undefined;
  }
  const leaving = new AbortController();
  onDestroy(() => {
    leaving.abort();
    for (const url of made.values()) if (url) URL.revokeObjectURL(url);
  });

  /** The pictures on their way into this note. Files shows no pictures, so it takes none. */
  const adding = bare
    ? undefined
    : untrack(() =>
        desk.addingTo(noteId, (words) => {
          ctx.toast(words, { kind: "error" });
        }),
      );
  $effect(() => {
    const page = area;
    if (!adding || !page) return;
    untrack(() => {
      adding.enter(
        {
          insert: page.insertPicture,
          added: (file) => {
            const entry = {
              id: file.id,
              name: file.name,
              parent: file.parent ?? place,
              kind: "file" as const,
              modified_at: file.modified_at,
            };
            mine = [...mine, entry];
          },
        },
        text,
      );
    });
    return () => {
      adding.leave(
        asNote(),
        untrack(() => text),
      );
    };
  });
  /** What the pictures have to know about the note, also after it was left. */
  function asNote() {
    return untrack(() => {
      const [from, { book, folder, within }] = [entry, origin];
      const title = from
        ? titleOf(from.name)
        : titleOf(named ?? nameOf(text, t.note));
      const parent = from?.parent ?? folder;
      const inside = from ? undefined : within;
      return {
        title,
        parent: parent ?? "",
        within: inside,
        draft: {
          book,
          parent,
          ...(inside && { within: inside }),
          name: from?.name ?? named ?? `${title}.md`,
        },
        file: () => base?.file ?? from?.id,
      };
    });
  }
  function addPictures(files: readonly File[], at: number, own: boolean): void {
    const pictures = files.filter(isPicture);
    const others = files
      .filter((file) => !isPicture(file))
      .map(({ name }) => name);
    if (others.length)
      ctx.toast(t.pictures.others(others.join(", ")), { kind: "error" });
    if (!adding || !pictures.length) return;
    const note = asNote();
    adding.add(
      pictures.map((file) =>
        pictureNamed(
          file,
          note.title,
          dayOf(new Date()),
          t.write.coming.unnamed,
        ),
      ),
      at,
      own,
      note,
    );
  }

  onMount(() => {
    if (canEdit) void prepare();
    void open();
    const hidden = (): void => {
      if (!document.hidden) return;
      void ticks?.flush();
      if (!heldUndo) void keep();
    };
    // A phone may end a page it hid, and nothing runs after that.
    document.addEventListener("visibilitychange", hidden);
    const unload = (event: BeforeUnloadEvent): void => {
      if (changed) event.preventDefault();
    };
    window.addEventListener("beforeunload", unload);
    const online = (): void => {
      if (offline) void autosave();
    };
    window.addEventListener("online", online);
    const closing = bare
      ? ctx.window.onBeforeClose(() => {
          const may = mayLeave();
          return may === true || inTime(ctx, may);
        })
      : undefined;
    return () => {
      closing?.();
      document.removeEventListener("visibilitychange", hidden);
      window.removeEventListener("beforeunload", unload);
      window.removeEventListener("online", online);
    };
  });
  onDestroy(() => {
    gone = true;
    pace.stop();
    void ticks?.flush();
    if (!given && !(heldUndo && desk.closing)) desk.track(keep());
  });

  const asking = new Asking(t);
  /** The person left without the text that could not be saved. */
  let given = false;
  /** Saves everything typed or ticked so far. False when something is still not saved. */
  export async function flush(): Promise<boolean> {
    await ticks?.flush();
    return keep();
  }
  /** For a page that goes with its text: saves it, and asks when that fails. */
  export function mayLeave(): MayLeave {
    if (given || (!changed && !saving && !ticks?.waiting)) return true;
    return asking
      .leave({
        name: title,
        unsaved: () => changed,
        save: flush,
        why: () => (offline ? t.noConnection : failure),
      })
      .then((yes) => (given = yes));
  }
  /** What to say about the save, and whether to read it out. */
  export function saying(): { readonly words: string; readonly loud: boolean } {
    return { words: status, loud };
  }

  // Somebody else's change shows by itself, unless there is text of one's own to keep.
  let seen: string | undefined;
  let ownEntry: string | undefined;
  $effect(() => {
    // A tick is saved over the version that was read, and finds such a change itself.
    if (ticks?.waiting) return;
    const now = entry?.modified_at;
    if (seen !== undefined && seen !== now && !changed && !saving) {
      if (ownEntry !== undefined && ownEntry === now) ownEntry = undefined;
      else {
        ownEntry = undefined;
        void load();
      }
    }
    seen = now;
  });

  async function prepare(): Promise<void> {
    Writer = await import("../write/Writer.svelte").then(
      (found) => found.default,
      () => null,
    );
    if (Writer || gone) return;
    failure = t.noEditor;
    if (phase === "ready") await format(text);
  }

  async function open(): Promise<void> {
    const left = await desk.left(noteId);
    if (gone) return;
    if (!left) {
      if (read) {
        text = read.text;
        base = read;
        await format(text);
        phase = "ready";
        return;
      }
      if (entry) {
        await load();
        return;
      }
      phase = "ready";
      text = start;
      return;
    }
    own = true;
    text = left.text;
    base = left.base;
    origin = { book: left.book, folder: left.parent, within: left.within };
    if (base || left.name !== nameOf(left.text, t.note)) named = left.name;
    phase = "ready";
    if (desk.undoRetained(noteId, left.text)) {
      heldUndo = true;
      failure = t.status.failed;
      pace.stop();
    } else {
      offline = true;
      pace.typed();
    }
  }

  async function load(): Promise<void> {
    if (!entry) return;
    try {
      const found = await readNote(ctx.api, entry.id, ctx.signal);
      if (gone || changed) return;
      if (ticks?.waiting) {
        // Looks again once the tick is saved or taken back.
        seen = "";
        return;
      }
      problem = undefined;
      if (!found) {
        phase = "large";
        return;
      }
      if (phase === "ready" && found.etag !== null && found.etag === base?.etag)
        return;
      const read = exact(found.bytes);
      if (read === undefined) {
        phase = "binary";
        return;
      }
      own = false;
      text = read;
      base = found.etag
        ? { file: entry.id, etag: found.etag, text: read }
        : undefined;
      await format(read);
      phase = "ready";
    } catch (error) {
      if (gone || ctx.signal.aborted) return;
      problem = around.problem(error);
      phase = "failed";
    }
  }

  async function format(read: string): Promise<void> {
    follow(read);
    // Written in place: the editor shows the text itself.
    if (canEdit && Writer !== null) return;
    const next = await parse(read, ctx.signal);
    if (read === text) parts = next;
  }

  /** Drops ticks bound to an earlier file version, as when the page moves to a copy. */
  function forgetTicks(): void {
    ticks = undefined;
    if (!gone) desk.follow(noteId, undefined);
  }

  /** Saves the ticks made in this version of the note. */
  function follow(read: string): void {
    forgetTicks();
    if (gone || !entry || !canEdit || base?.text !== read) return;
    let apart = false;
    over = read;
    const now: Ticks = new Ticks(
      ctx.api,
      title,
      { ...base, text: read },
      undefined,
      {
        show: (next, other) => {
          // Text of one's own is not put over what somebody else wrote: its save finds that out.
          // The version stays the one it was typed over, also when the ticks are saved after that.
          if (other !== undefined && own) apart = true;
          if (apart && own) {
            // The saved ticks are in both texts, so that one taken back since is a change.
            if (other === undefined && base) base = { ...base, text: over };
          } else {
            over = now.text;
            base = next;
            if (other !== undefined) text = now.text;
            if (!gone) onsaved();
          }
          if (other === undefined) {
            // The server took a save, so what an earlier one was refused for is over.
            offline = later = alone = false;
            failure = "";
          }
          if (!gone && other === undefined && text !== now.text) pace.typed();
        },
        back: (before, trouble) => {
          // Typed and taken back: there is no text of one's own to keep.
          if (text === before) own = false;
          if (!own) {
            text = before;
            return;
          }
          if (!trouble || gone) return;
          if (trouble.kind === "changed") {
            // Nothing was refused. The save of the text joins their change or keeps both.
            pace.typed();
            return;
          }
          loud = true;
          if (trouble.kind === "unsure") {
            offline = true;
            later = false;
            failure = "";
            pace.again();
          } else if (trouble.kind === "later") {
            offline = false;
            later = true;
            failure = t.save.refused(trouble.why);
            pace.again();
          } else {
            offline = false;
            later = false;
            failure = t.save.refused(trouble.why);
            pace.stop();
          }
        },
        texts: t,
        say: (words, trouble: TickFailure | undefined) => {
          // With text of one's own, the save that carries it is what is said.
          if (trouble && own && (!gone || saving)) return;
          ctx.toast(words, { kind: "error" });
        },
      },
    );
    ticks = now;
    desk.follow(noteId, now);
  }

  const pace = new Pace(() => void autosave());
  async function autosave(): Promise<void> {
    // The save that runs starts the pace again. After a refusal the person decides,
    // unless it had nothing to do with them.
    if (gone || lost || !changed || saving || (failure && !later)) return;
    // The first line names the file, so the first save waits until it is written.
    if (fresh && !named && !offline && area?.onFirstLine()) return;
    await keep(true);
  }

  /** Puts what was typed into the file. True when nothing is left to save. */
  async function keep(quiet = false): Promise<boolean> {
    const pageTitle = untrack(() => title);
    const stillChanged = (): boolean => changed;
    if (!changed) {
      // Until the page is ready, a draft that was refused may still be on its way into it.
      if (phase === "ready") desk.release(noteId, base);
      return true;
    }
    pace.saving();
    loud = !quiet || offline || failure !== "";
    if (!quiet) heldUndo = false;
    const sent = text;
    const from = entry;
    const away = lost;
    saving = true;
    said = "";
    // Tried again by itself, what was said about it stands until there is an answer.
    if (!quiet) failure = "";
    const draft = drafted();
    const pending = ticks;
    if (pending?.waiting) {
      // Two saves of one version would make the second a conflict.
      desk.hold(noteId, draft);
      const trouble = await pending.flush();
      // Somebody who leaves gets one try for the text itself, and is told what became of it.
      if (trouble && trouble.kind !== "changed" && !gone) {
        saving = false;
        return false;
      }
      // Taken back while the ticks were on their way: there is nothing to save.
      if (from && base && (text === base.text || text === pending.text)) {
        desk.release(noteId, base);
        saving = false;
        return true;
      }
    }
    const report = await desk.save(noteId, { ...draft, base }).finally(() => {
      saving = false;
    });
    if (report.aside) {
      given = true;
      pace.stop();
      ctx.toast(report.message, { kind: "error" });
      if (!gone) onclose();
      return true;
    }
    offline = report.unsure === true;
    later = report.later === true;
    const { written } = report;
    if (written) ownEntry = written.modified_at;
    alone = report.alone === true;
    denied = report.denied === true;
    if (report.undoRefused) {
      offline = false;
      later = false;
      failure = "";
      denied = false;
      alone = false;
      ctx.toast(gone ? `${pageTitle}: ${report.message}` : report.message, {
        kind: "error",
      });
      if (report.retained) {
        pace.stop();
        return false;
      }
      if (gone) {
        pace.stop();
        return true;
      }
      const accepted = report.accepted;
      if (accepted?.text !== undefined) {
        if (text === sent) {
          base = accepted;
          text = accepted.text;
          own = false;
          said = "";
          if (entry) follow(accepted.text);
          pace.stop();
          if (report.alone) {
            await load();
            return !changed;
          }
          return true;
        }
        base = accepted;
        own = true;
        pace.answered();
        pace.typed();
        return false;
      }
      pace.answered();
      if (!stillChanged()) await load();
      return !stillChanged();
    }
    if (offline && !gone) {
      loud = true;
      pace.again();
      failure = "";
      return false;
    }
    if (later && !gone) pace.again();
    else pace.answered();
    if (!written) {
      failure = alone
        ? from
          ? t.save.changedNoPlace(title)
          : t.save.noNotebook
        : report.message;
      if (gone)
        ctx.toast(
          from
            ? `${pageTitle}: ${failure}`
            : away
              ? failure
              : t.save.reopen(failure),
          {
            kind: "error",
          },
        );
      return false;
    }
    failure = "";
    const other: Entry | undefined = written.copy
      ? {
          id: written.copy,
          parent: written.parent ?? origin.folder ?? "",
          kind: "file",
          name: written.name,
          modified_at: "",
        }
      : undefined;
    if (from && other) {
      ctx.toast(t.save.both(pageTitle, titleOf(written.name)));
    }
    if (from && other && !written.base && text !== sent) {
      // The version of the other note is not known: the next save reads that note first.
      forgetTicks();
      base = { file: other.id, etag: "", text: sent };
      if (!gone) pace.typed();
      onsaved(gone ? undefined : other);
      return false;
    }
    const next = written.base;
    if (next?.text !== undefined && next.text !== sent) {
      await receive(next, next.text, sent);
      if (!quiet || gone || other) onsaved(gone ? undefined : other);
      return !changed;
    }
    // After somebody else's change, this pane goes on with the separate note.
    base =
      written.base ?? (other ? undefined : base && { ...base, text: sent });
    own = text !== sent;
    if (own && !gone) pace.typed();
    if (base && entry) follow(sent);
    said = t.status.saved;
    if (other && !written.base) {
      // The file is there, but not its version. Reading it finds that, unless more was typed.
      forgetTicks();
      if (text !== sent) {
        onsaved();
        return false;
      }
      phase = "loading";
      onsaved(other);
      await tick();
      await load();
      return true;
    }
    // Somebody who left does not want to be taken back. The list finds a quiet save by itself.
    if (!quiet || gone || other) onsaved(gone ? undefined : other);
    return true;
  }

  /** The person knows that somebody else writes here too. */
  let told = false;
  /** The file has `both` now: what was sent, and what somebody else changed. */
  async function receive(
    next: NonNullable<typeof base>,
    both: string,
    sent: string,
  ): Promise<void> {
    if (gone) return;
    let mine = text;
    let shown = mine === sent ? both : await join(sent, mine, both);
    // More may have been typed while the texts were joined.
    while (mine !== text) {
      mine = text;
      shown = await join(sent, mine, both);
    }
    if (shown === undefined) {
      // Typed next to their change. The next save finds that out, and keeps both.
      // A new note has no older version: none is named, so the save reads the file first.
      forgetTicks();
      base = { ...(base ?? { file: next.file, etag: "" }), text: sent };
      pace.typed();
      return;
    }
    base = next;
    text = shown;
    own = shown !== both;
    follow(both);
    if (own) pace.typed();
    said = t.status.saved;
    // Two people who write at the same time add something to each other all the time.
    if (!told) ctx.toast(t.save.joined(title));
    told = true;
  }

  async function keepCopy(): Promise<void> {
    saving = true;
    const { written, message } = await saveCopy(
      ctx.api,
      {
        parent: null,
        name: entry?.name ?? named ?? nameOf(text, t.note),
        text,
      },
      t,
    );
    saving = false;
    if (!written) {
      failure = message;
      return;
    }
    ctx.toast(t.save.ownNotes(titleOf(written.name)));
    discard();
  }

  function discard(): void {
    desk.drop(noteId);
    pace.stop();
    offline = false;
    if (!entry) {
      base = undefined;
      text = start;
      onclose();
      return;
    }
    failure = "";
    alone = false;
    base = undefined;
    phase = "loading";
    void load();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey)
      return;
    const key = event.key.toLowerCase();
    if (key === "s" && writing) void keep();
    else if (key === "e" && writing && phase === "ready") source = !source;
    else return;
    event.preventDefault();
  }

  /** Saves what is on the page. False when the file does not have all of it. */
  export async function settle(): Promise<boolean> {
    await ticks?.flush();
    return keep();
  }

  /** Asks for a name, once the file has all that was typed: a rename changes the links in it. */
  async function rename(to?: string): Promise<void> {
    const note = entry?.id;
    if (!(await settle()) || gone || entry?.id !== note) return;
    suggest = to;
    renaming = true;
  }
  /** Whether a picture is still on its way, which `then` would lose. */
  function pending(then: "move" | "delete"): boolean {
    if (!adding?.items.length) return false;
    ctx.toast(t.pictures.waiting[then]);
    return true;
  }
  /** Asks for a folder, once the file has all that was typed: a move changes the links in it. */
  async function move(): Promise<void> {
    const note = entry;
    if (!note || !onmove || pending("move")) return;
    if (!(await settle()) || gone || entry.id !== note.id) return;
    onmove({ ...note, parent: place });
  }
  let looking = $state(false);
  /** Shows the versions, once the text on the page is one: a restore then loses nothing. */
  async function look(): Promise<void> {
    const note = entry?.id;
    if (!(await settle()) || gone || entry?.id !== note) return;
    looking = true;
  }
  let deleting = $state(false);
  /** Deletes the note once its file has all that was typed, so that Undo brings everything back. */
  async function remove(): Promise<void> {
    const note = entry;
    if (!note || !ondelete || deleting) return;
    if (pending("delete")) return;
    deleting = true;
    try {
      await ticks?.flush();
      // A save beside somebody else's change may have made this the page of another note.
      const same = (): boolean => !gone && asNote().file() === note.id;
      if ((await keep()) && same()) await ondelete({ ...note, parent: place });
    } catch {
      if (!ctx.signal.aborted)
        ctx.toast(t.notDeleted(titleOf(note.name)), {
          kind: "error",
        });
    } finally {
      deleting = false;
    }
  }
  /** The file name the title would give, when it has another one. */
  const wanted = $derived.by(() => {
    if (!first?.heading) return undefined;
    const next = titleOf(nameOf(first.says));
    return next === title ? undefined : next;
  });

  const items = $derived<readonly MenuItem[]>([
    ...(bare
      ? []
      : [
          {
            id: "picture",
            label: t.menu.picture,
            onselect: () => area?.choosePictures(),
          },
        ]),
    ...(entry
      ? [
          {
            id: "rename",
            label: t.menu.rename,
            onselect: () => {
              void rename();
            },
          },
          ...(wanted
            ? [
                {
                  id: "name",
                  label: t.menu.nameFile(wanted),
                  onselect: () => {
                    void rename(wanted);
                  },
                },
              ]
            : []),
          ...(onmove
            ? [
                {
                  id: "move",
                  label: t.menu.move,
                  onselect: () => {
                    void move();
                  },
                },
              ]
            : []),
          {
            id: "versions",
            label: t.menu.versions,
            onselect: () => {
              void look();
            },
          },
        ]
      : []),
    {
      id: "source",
      label: source ? t.menu.finished : t.menu.markdown,
      onselect: () => {
        source = !source;
      },
    },
    ...(entry && ondelete
      ? [
          {
            id: "delete",
            label: t.menu.delete,
            danger: true,
            onselect: () => {
              void remove();
            },
          },
        ]
      : []),
  ]);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="pane" inert={deleting} {onkeydown}>
  {#if !bare && (!lost || changed)}
    <header>
      {#if onback}
        <IconButton label={t.back} icon="chevron-left" onclick={onback} />
      {/if}
      <!-- The page says its title itself: here it is for the eye only. -->
      <p class={["path", { scrolled }]}>
        {#if where}<span class="where">{where}</span><span aria-hidden="true">
            ›
          </span>{/if}<span class="file">{title}</span>
      </p>
      {#if scrolled}<p class="heading" aria-hidden="true">{heading}</p>{/if}
      <!-- Saves come and go all the time. Read out is that one was asked for, failed, or works again. -->
      <p class="said" role="status" aria-live={loud ? "polite" : "off"}>
        {status}
      </p>
      {#if phase === "ready" && writing}
        <MenuButton label={t.menu.more} icon="more" variant="quiet" {items} />
      {/if}
    </header>
  {/if}
  {#if lost && changed}
    <div class="alert" role="alert">
      <p>{t.lost.unsaved}</p>
      <Button size="sm" loading={saving} onclick={() => void keepCopy()}>
        {t.action.copy}
      </Button>
    </div>
  {:else if failure}
    <div class="alert" role="alert">
      <p>{failure}</p>
      {#if changed}
        {#if alone}
          <Button size="sm" loading={saving} onclick={() => void keepCopy()}>
            {t.action.copy}
          </Button>
        {:else}
          <Button size="sm" loading={saving} onclick={() => void keep()}>
            {t.action.save}
          </Button>
          {#if denied}
            <Button size="sm" loading={saving} onclick={() => void keepCopy()}>
              {t.action.copy}
            </Button>
          {/if}
        {/if}
        <Button size="sm" variant="quiet" onclick={discard}>
          {t.action.discard}
        </Button>
      {/if}
    </div>
  {/if}
  {#if offline && changed}
    <!-- For a low window, where the line that says it has given up its room. -->
    <p class="low" role="status">{status}</p>
    {#if !keeps}
      <p class="unkept" role="status">
        {t.status.unkept}
      </p>
    {/if}
  {/if}
  {#if fresh && !lost}<p class="who">{who}</p>{/if}
  {#if adding}<p class="unseen" role="status">{adding.said}</p>{/if}
  <!-- Focusable where nothing in it is, so the keyboard can scroll a long note. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class={[
      "body",
      {
        text: phase === "ready" && !writing && text.trim() !== "",
        page: phase === "ready" && writing,
        named: phase === "ready" && above,
      },
    ]}
    bind:this={page}
    {@attach aboveKeyboard}
    {onscroll}
    ondragover={(event) => {
      if (area && adding && event.dataTransfer?.types.includes("Files"))
        event.preventDefault();
    }}
    ondrop={(event) => {
      // Beside the text, which takes what is dropped on it itself.
      if (
        event.defaultPrevented ||
        !area ||
        !adding ||
        !event.dataTransfer?.files.length
      )
        return;
      event.preventDefault();
      area.addFiles([...event.dataTransfer.files], Infinity);
    }}
    onfocusin={() => {
      inside = true;
    }}
    onfocusout={() => {
      inside = false;
      if (!given && fresh && changed) pace.typed();
    }}
    tabindex={writing ? undefined : 0}
    role="region"
    aria-label={lost && !changed ? t.note : title}
  >
    {#if phase === "ready" && above && !(lost && !changed)}
      <h1 class={["name", { gone: begins }]}>
        {#if begins}
          {title}
        {:else if entry && canEdit}
          <button
            type="button"
            title={t.menu.rename}
            onclick={() => {
              void rename();
            }}
          >
            {title}
          </button>
        {:else}{title}{/if}
      </h1>
    {/if}
    {#if lost && !changed}
      <EmptyState icon="lock" title={t.lost.title} description={t.lost.about} />
    {:else if phase === "loading"}
      <div class="center"><Spinner label={t.opening} /></div>
    {:else if phase === "failed" && problem}
      <ProblemView {problem} onretry={() => void load()} />
    {:else if phase === "large" || phase === "binary"}
      <EmptyState
        icon="file-text"
        title={phase === "large" ? t.page.tooLong : t.page.notText}
        description={t.page.unchanged}
      >
        {#snippet actions()}
          <Button
            onclick={() =>
              void ctx.openModule("files", `/file/${entry?.id ?? ""}`)}
          >
            {t.page.openInFiles}
          </Button>
        {/snippet}
      </EmptyState>
    {:else if Writer && writing}
      <Writer
        bind:this={area}
        bind:text
        {source}
        titled={begins || !(bare || above)}
        label={entry ? t.page.textOf(title) : t.page.textOfNew}
        placeholder={fresh && !named ? t.page.firstLine : t.page.write}
        focused={fresh}
        {...bare
          ? {}
          : { find: (words: string) => tree?.offers(words, place) ?? [] }}
        known={({ name }: NoteLink) =>
          bare || !name || tree?.resolve(name, place) !== undefined}
        {...bare
          ? {}
          : {
              findPicture: (words: string) =>
                pictures?.offers(words, place) ?? [],
            }}
        picture={pictureAt}
        {...adding && { adding, onpictures: addPictures }}
        notes={known}
        onfollow={(link: NoteLink | PathLink) => {
          if ("path" in link || link.name) onfollow(link, place);
          else if (link.heading) area?.goTo(link.heading);
        }}
        {...ontag && { ontag }}
        ontick={(at: number, done: boolean) => {
          if (changed || saving || !ticks) return false;
          own = false;
          ticks.set(at, done);
          over = ticks.text;
          return true;
        }}
        oninput={() => {
          own = true;
          given = false;
          if (heldUndo) {
            heldUndo = false;
            failure = "";
          }
          pace.typed();
        }}
      />
    {:else if canEdit && !lost && Writer === undefined}
      <div class="center"><Spinner label={t.opening} /></div>
    {:else if parts?.length}
      <NoteView
        tree={parts}
        titled={begins}
        known={({ name }: NoteLink) =>
          !name || tree?.resolve(name, place) !== undefined}
        onfollow={(link: NoteLink | PathLink) => {
          if ("path" in link || link.name) onfollow(link, place);
          else goToHeading(page, link.heading);
        }}
        {ontag}
        picture={pictureAt}
      />
    {:else if text.trim()}
      <pre>{text}</pre>
    {:else}
      <EmptyState icon="file-text" title={t.empty} />
    {/if}
    {#if entry && !bare && !lost && phase === "ready"}
      <LinkedFrom api={ctx.api} id={entry.id} {tree} {onopen} />
    {/if}
  </div>
</div>

<LeaveQuestion {asking} />
{#if entry && !bare && canEdit && !lost}
  <Rename
    {ctx}
    note={{ ...entry, parent: place }}
    {shared}
    {suggest}
    bind:open={renaming}
    onrenamed={() => {
      onsaved();
    }}
  />
  <Versions
    {ctx}
    note={{ ...entry, parent: place }}
    bind:open={looking}
    onrestored={() => {
      onsaved();
    }}
  />
{/if}

<style>
  .pane {
    display: flex;
    flex-direction: column;
    block-size: 100%;
    min-inline-size: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-block-size: var(--control-lg);
    padding: var(--space-2) var(--space-4);
  }
  .pane:global([data-low]) > header,
  .pane:not(:global([data-low])) > .low {
    display: none;
  }
  .low,
  .unkept {
    margin: 0;
    padding-inline: var(--space-4);
    color: var(--ink-muted);
    font: var(--type-meta);
    text-align: end;
  }
  .path,
  .heading {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .path {
    display: flex;
    gap: var(--space-1);
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .path span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .path .where {
    flex: 0 1 auto;
  }
  .path .file {
    flex: 0 10 auto;
    min-inline-size: 30%;
  }
  .unseen,
  .path.scrolled {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    clip-path: inset(50%);
  }
  .heading {
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .name {
    box-sizing: border-box;
    justify-self: center;
    inline-size: min(100%, 45rem);
    margin: 0;
    padding: var(--space-4) var(--space-4) 0;
    font: var(--type-display);
    letter-spacing: var(--type-display-tracking);
    hyphens: auto;
    overflow-wrap: anywhere;
  }
  .name.gone {
    visibility: hidden;
  }
  .name button {
    all: unset;
    display: block;
    inline-size: 100%;
    cursor: pointer;
  }
  .name button:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  .said {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    white-space: nowrap;
  }
  .who {
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    margin: 0 auto;
    padding-inline: var(--space-4);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .alert {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-2) var(--space-4);
    border-block: 1px solid var(--line);
    background: var(--surface-sunken);
  }
  .alert p {
    flex: 1 1 16rem;
    margin: 0;
  }
  .body {
    flex: 1;
    display: grid;
    min-block-size: 0;
    margin-block-end: var(--keyboard, 0);
    overflow-y: auto;
  }
  /* The note takes the room there is, so a press below its text writes at its end. */
  .body.page {
    grid-template-rows: 1fr auto;
  }
  .body.page.named {
    grid-template-rows: auto 1fr auto;
  }
  .body.text {
    align-content: start;
  }
  .body:focus-visible {
    outline: none;
    box-shadow: inset var(--focus-ring);
  }
  .center {
    display: grid;
    place-items: center;
  }
  pre {
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    margin: 0;
    padding: var(--space-4);
    justify-self: center;
    font: var(--type-body-touch);
    letter-spacing: var(--type-body-touch-tracking);
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
