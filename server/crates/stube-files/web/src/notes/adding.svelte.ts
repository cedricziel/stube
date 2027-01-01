/**
 * Pictures on their way into a note (notes-app D4). The note keeps its text as it is until a
 * picture is in its folder; only then the text gets a link to it. The uploads outlive the pane of
 * the note, so a note that was left gets its link as well.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import type { FileNode } from "../api.ts";
import { type Base, exact, readNote } from "../note-save.ts";
import type { NoteTexts } from "../texts/note-en.ts";
import { type UploadItem, uploads } from "../upload.ts";
import { type Desk, type Draft, join } from "./desk.ts";
import { UNWRITABLE } from "./tree.ts";

/** The types the server makes previews of, by the endings of their names. */
const TYPES: Readonly<Record<string, string>> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  heic: "image/heic",
  heif: "image/heif",
};

/** The ending of a picture's name; a file without one has it from its type. */
function endingOf({ name, type }: File): string | undefined {
  const ending = /\.([a-z0-9]+)$/i.exec(name)?.[1];
  if (ending) return ending.toLowerCase() in TYPES ? ending : undefined;
  return Object.keys(TYPES).find((one) => TYPES[one] === type);
}

export const isPicture = (file: File): boolean => endingOf(file) !== undefined;

/** The names that systems give to what has none: a pasted screenshot, a photo just taken. */
const NAMELESS = /^(?:image|blob)?$/i;

/** `file` with a name to find it by. One without gets the title of the note and the day. */
export function named(
  file: File,
  title: string,
  day: string,
  unnamed: string,
): File {
  const ending = endingOf(file) ?? "png";
  const own = file.name.replace(/\.[a-z0-9]+$/i, "").trim();
  // The longest part that ends with a whole sign, so that the day still fits into a file name.
  const from =
    /^.{0,60}/u
      .exec(
        title
          .replace(/[[\]|#^\\/:*?"<>]+/g, " ")
          .replace(/\s+/g, " ")
          .trim() || unnamed,
      )?.[0]
      .trim() ?? "";
  const name = NAMELESS.test(own) ? `${from} ${day}` : own;
  return new File([file], `${name}.${ending}`, {
    type: TYPES[ending.toLowerCase()] ?? file.type,
    lastModified: file.lastModified,
  });
}

/** What to write in a note to show the picture `name` of the same folder. */
export function linkTo(name: string): string {
  if (!UNWRITABLE.test(name)) return `![[${name}]]`;
  const words = name
    .replace(/\.\w+$/, "")
    .replace(/[[\]\\`*_<>|#~&!\s]+/g, " ")
    .trim();
  const address = encodeURIComponent(name).replace(
    /[()*_~'!]/g,
    (sign) => `%${sign.charCodeAt(0).toString(16).toUpperCase()}`,
  );
  return `![${words}](${address})`;
}

/** The sign of an item or a quote, with nothing behind it yet. */
const BEGUN = /^\s*(?:>\s*)*(?:(?:[-*+]|\d{1,9}[.)])(?:\s+\[[ xX]\])?\s*)?$/;

/**
 * What goes in to show a picture behind `before` and in front of `after`, the rest of the note.
 * A picture at the end of a line gets a line of its own, and one among words stands apart from them.
 */
export function insertion(
  link: string,
  own: boolean,
  before: string,
  after: string,
  end = "\n",
): string {
  if (!own)
    return `${/\S$/.test(before) ? " " : ""}${link}${/^\S/.test(after) ? " " : ""}`;
  const line = before.slice(before.lastIndexOf("\n") + 1);
  if (BEGUN.test(line)) return link + end;
  return end + link + (after ? "" : end);
}

/** One picture whose link is not in the note yet. */
export class Coming {
  readonly file: File;
  /** Nothing stood behind it in its line when it was added. */
  readonly own: boolean;
  /** Its place in the text of the note, in characters. */
  at: number;
  upload = "";
  percent = $state(0);
  /** Why it is not there; unset while it is on its way. */
  error = $state<string>();
  /** It is in the folder; only its link is missing. */
  there = false;
  /** Trying again may help. */
  again = $state(true);

  constructor(file: File, at: number, own: boolean) {
    this.file = file;
    this.at = at;
    this.own = own;
  }
  get name(): string {
    return this.file.name;
  }
}

/** Those not in their note yet that may still get there. */
let onTheWay: readonly Coming[] = [];
const ask = (event: BeforeUnloadEvent): void => {
  event.preventDefault();
};
/** The browser asks before the tab goes, also once the window of the note is closed. */
function onWay(coming: Coming, is: boolean): void {
  onTheWay = [
    ...onTheWay.filter((one) => one !== coming),
    ...(is ? [coming] : []),
  ];
  if (onTheWay.length) window.addEventListener("beforeunload", ask);
  else window.removeEventListener("beforeunload", ask);
}

/** Where the pictures go, and what the note is when nobody has it open. */
export interface Note {
  readonly title: string;
  readonly parent: string;
  /** The path of a folder in `parent` that may not be there yet. */
  readonly within?: string | undefined;
  readonly draft: Omit<Draft, "base" | "text">;
  /** Its file, unset before the first save. */
  readonly file: () => string | undefined;
}

/** The page that shows the note. */
interface Page {
  /** Puts the link into the text and tells where the text goes on. */
  readonly insert: (coming: Coming, link: string) => void;
  readonly added: (file: FileNode) => void;
}

export class Adding {
  readonly #api: ApiAccess;
  readonly #desk: Desk;
  readonly #id: string;
  readonly #say: (words: string) => void;
  readonly texts: NoteTexts;
  items = $state.raw<readonly Coming[]>([]);
  /** What happened last, for a screen reader. */
  said = $state("");
  #page: Page | undefined;
  /** The note as it was left, which the places of the pictures belong to. */
  #left: { note: Note; text: string } | undefined;
  #made: string | undefined;
  #last = Promise.resolve();
  #stop: (() => void) | undefined;

  constructor(
    api: ApiAccess,
    desk: Desk,
    id: string,
    say: (words: string) => void,
    texts: NoteTexts,
  ) {
    this.texts = texts;
    this.#api = api;
    this.#desk = desk;
    this.#id = id;
    this.#say = say;
  }

  /** The note is open. A text that changed meanwhile has no place for the pictures but its end. */
  enter(page: Page, text: string): void {
    if (this.#left && this.#left.text !== text)
      for (const one of this.items) one.at = text.length;
    this.#page = page;
  }

  leave(note: Note, text: string): void {
    this.#page = undefined;
    this.#left = { note, text };
  }

  /** Sends `files` to the folder of the note, to be shown at `at`. */
  add(files: readonly File[], at: number, own: boolean, note: Note): void {
    const coming = files.map((file) => new Coming(file, at, own));
    this.items = [...this.items, ...coming];
    for (const one of coming) onWay(one, true);
    this.said = this.texts.write.coming.uploading(
      coming.map(({ name }) => name).join(", "),
    );
    // Once for each, since the queue tells what it made but not from what.
    for (const one of coming)
      [one.upload = ""] = uploads.add(
        [
          {
            file: one.file,
            parent: note.parent,
            quiet: true,
            texts: this.texts.upload,
            ...(note.within && { path: note.within.split("/") }),
          },
        ],
        undefined,
        (file) => {
          this.#arrived(one, file);
        },
      );
    this.#stop ??= uploads.subscribe(() => {
      this.#follow(uploads.items, note.title);
    });
    this.#follow(uploads.items, note.title);
  }

  retry(coming: Coming): void {
    uploads.retry(coming.upload);
  }

  remove(coming: Coming): void {
    this.#drop(coming);
    uploads.cancel(coming.upload);
  }

  #drop(coming: Coming): void {
    onWay(coming, false);
    this.items = this.items.filter((one) => one !== coming);
    if (this.items.length) return;
    this.#stop?.();
    this.#stop = undefined;
  }

  #follow(all: readonly UploadItem[], title: string): void {
    for (const one of this.items) {
      if (one.there) continue;
      const item = all.find(({ id }) => id === one.upload);
      // Taken off the list of uploads in Files.
      if (!item || item.state === "cancelled") {
        this.#drop(one);
        continue;
      }
      one.percent = item.size ? Math.floor((100 * item.sent) / item.size) : 0;
      const error =
        item.state === "failed"
          ? (item.error ?? this.texts.upload.failed).replace(/[^.!?]$/, "$&.")
          : undefined;
      if (error !== undefined && one.error === undefined) {
        this.said = this.texts.write.coming.missing(one.name, error);
        if (!this.#page) this.#say(`${title}: ${this.said}`);
      }
      one.error = error;
      onWay(one, error === undefined);
      one.again = item.retryable;
    }
  }

  #arrived(coming: Coming, file: FileNode): void {
    if (!this.items.includes(coming)) return;
    coming.there = true;
    const link = linkTo(file.name);
    if (this.#page) this.#show(this.#page, coming, link, file);
    else this.#last = this.#last.then(() => this.#late(coming, link, file));
  }

  #show(page: Page, coming: Coming, link: string, file: FileNode): void {
    page.added(file);
    page.insert(coming, link);
    this.said = this.texts.write.coming.there(file.name);
    this.#drop(coming);
  }

  /** The others at the same place come after what went in there; an open page moved the rest already. */
  moved(coming: Coming, by: number, open = false): void {
    const from = this.items.indexOf(coming);
    for (const [index, one] of this.items.entries())
      if (
        one !== coming &&
        ((!open && one.at > coming.at) ||
          (one.at === coming.at && index > from))
      )
        one.at += by;
  }

  /** Puts the link into a note that nobody has open here any more. */
  async #late(coming: Coming, link: string, file: FileNode): Promise<void> {
    const left = this.#left;
    if (!left) return;
    const { note } = left;
    try {
      const draft = await this.#desk.left(this.#id);
      const now = draft ?? (await this.#read(this.#made ?? note.file()));
      // Opened again meanwhile.
      if (this.#page) {
        this.#show(this.#page, coming, link, file);
        return;
      }
      const at = Math.min(coming.at, left.text.length);
      const [before, after] = [left.text.slice(0, at), left.text.slice(at)];
      const put = insertion(
        link,
        coming.own,
        before,
        after,
        left.text.includes("\r\n") ? "\r\n" : "\n",
      );
      const mine = before + put + after;
      const theirs = now?.text ?? left.text;
      const text =
        theirs === left.text
          ? mine
          : ((await join(left.text, mine, theirs)) ??
            `${theirs.trimEnd()}\n\n${link}\n`);
      const { written, why, message } = await this.#desk.save(this.#id, {
        ...(draft ?? note.draft),
        base: now?.base,
        text,
      });
      if (!written) throw new Error(why ?? message);
      this.#made = written.base?.file ?? written.copy ?? this.#made;
      this.moved(coming, put.length);
      this.#left = { note, text: mine };
    } catch (error) {
      const why =
        error instanceof ProblemError
          ? this.texts.upload.other(error.title)
          : (error as Error).message;
      this.#say(this.texts.write.coming.notLinked(file.name, note.title, why));
    }
    this.#drop(coming);
  }

  async #read(
    file: string | undefined,
  ): Promise<{ text: string; base: Base } | undefined> {
    if (file === undefined) return undefined;
    // No window's signal: the note may be left by closing it.
    const read = await readNote(this.#api, file, new AbortController().signal);
    const text = read && exact(read.bytes);
    if (!read?.etag || typeof text !== "string")
      throw new Error(this.texts.write.coming.noteUnread);
    return { text, base: { file, etag: read.etag, text } };
  }
}
