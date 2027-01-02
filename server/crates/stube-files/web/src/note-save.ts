/**
 * Saves a Markdown note in place (spec `files-offline-notes`): the content is replaced only while
 * it is still at the version the text was based on, and otherwise the text is kept beside it.
 * Loaded apart from the Files window, which only needs {@link Base}.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import {
  appendUpload,
  createUpload,
  INSUFFICIENT_STORAGE,
  transient,
} from "@stube/upload";
import {
  createFile,
  ensureFolder,
  fileContent,
  listSpaces,
  newKey,
  pathId,
  type FileNode,
} from "./api.ts";
import { clientOf } from "./client.ts";
import type { NoteTexts } from "./texts/note.ts";
import { tooOldToRepeat } from "@stube/ui";

export const NOTE_LIMIT = 1024 * 1024;

/** The version a draft's text is based on, and the text of that version when it is known. */
export interface Base {
  readonly file: string;
  readonly etag: string;
  readonly text?: string;
}

/** A note's bytes and their version; null when it is over {@link NOTE_LIMIT}. */
export async function readNote(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<{ bytes: Uint8Array<ArrayBuffer>; etag: string | null } | null> {
  const response = await fileContent(api, id, false, signal);
  const reader = response.body?.getReader();
  if (!reader) throw new Error("Missing file body");
  // A newer version may be larger than the one in the folder listing.
  const bytes = new Uint8Array(NOTE_LIMIT);
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (size + value.byteLength > NOTE_LIMIT) {
      await reader.cancel();
      return null;
    }
    bytes.set(value, size);
    size += value.byteLength;
  }
  return { bytes: bytes.subarray(0, size), etag: response.headers.get("etag") };
}

/** Decodes a note, or undefined when its bytes would not come back the same. */
export function exact(bytes: BufferSource): string | undefined {
  try {
    // A byte order mark stays in the text, so a save keeps it.
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
      bytes,
    );
  } catch {
    return undefined;
  }
}

/** The version of `file`, when it holds exactly `text`. */
export async function holding(
  api: ApiAccess,
  file: string,
  text: string,
  signal: AbortSignal,
): Promise<Base | undefined> {
  const current = await readNote(api, file, signal);
  if (!current?.etag) return undefined;
  const sent = new TextEncoder().encode(text);
  return current.bytes.length === sent.length &&
    current.bytes.every((byte, i) => byte === sent[i])
    ? { file, etag: current.etag, text }
    : undefined;
}

export interface Request {
  readonly base: Base;
  /** The folder a separate file goes to; null when the person cannot see it. */
  readonly parent: string | null;
  readonly name: string;
  readonly text: string;
  /** Joins two texts that began as `base`; undefined when both have to be kept. */
  readonly join?:
    | ((
        base: string,
        mine: string,
        theirs: string,
      ) => Promise<string | undefined>)
    | undefined;
  /** The version is unknown: update, join or keep both from `base.text` and the file as it is now. */
  readonly reconcile?: true;
}

export interface Report {
  /** What happened, for the person. */
  readonly message: string;
  /** Unset when nothing was written. */
  readonly written?: {
    /**
     * What the next save replaces; unset when that version could not be read. Its text is another
     * one than was sent when somebody else's changes are in it now.
     */
    readonly base: Base | undefined;
    readonly name: string;
    /** When the server says the version was changed. */
    readonly modified_at?: string;
    /** The folder of a separate file, unset when the note itself was written. */
    readonly parent?: string;
    /** The ID of that separate file. */
    readonly copy?: string;
  };
  /** Why nothing was written, without what became of the text. */
  readonly why?: string;
  /** No answer came, so the change may have been made. */
  readonly unsure?: true;
  /** A keyed write may have landed: its answer was lost, or a gateway/proxy replaced it. */
  readonly unanswered?: true;
  /** The same save may be taken later, without anything the person decides about this note. */
  readonly later?: true;
  /** Someone else changed the note, and the person can add no file beside it. */
  readonly alone?: true;
  /** The person may not change the note any more, or it is gone. */
  readonly denied?: true;
  /** The refused save was an undo, which was dropped and the file is shown as it is. */
  readonly undoRefused?: true;
  /** The server version already accepted before an undo was refused. */
  readonly accepted?: Base;
  /** The refused undo stays for the next close or open instead of being dropped. */
  readonly retained?: true;
  /** The new note may be there already, so the person decides about the text in the list. */
  readonly aside?: true;
}

export interface Keys {
  readonly key: string;
  readonly copyKey: string;
  /** When a new note was first sent. The server forgets a key after a day. */
  readonly at?: number | undefined;
}

/** The keys of saves the server has not answered definitively, by base version and text. */
const unanswered = new Map<string, Keys>();

const attemptOf = ({
  base,
  text,
  reconcile,
}: Pick<Request, "base" | "text"> & { reconcile?: true | undefined }) =>
  `${base.file} ${base.etag} ${text}${reconcile ? " reconcile" : ""}`;

/** The keys {@link save} sends `request` with: those of its last try, or `known` from before a reload. */
export function keysOf(
  request: Pick<Request, "base" | "text"> & {
    readonly reconcile?: true | undefined;
  },
  known?: Keys,
): Keys {
  const attempt = attemptOf(request);
  const keys = unanswered.get(attempt) ??
    known ?? { key: newKey(), copyKey: newKey() };
  unanswered.set(attempt, keys);
  return keys;
}

/** What a new note is made from. */
type New = Omit<Request, "base" | "reconcile" | "join"> & {
  readonly within?: string | undefined;
};

/** The same for {@link saveCopy}. `renew` gives up a key that is too old to repeat. */
export function newKeysOf(
  { parent, within, name, text }: New,
  known?: Keys,
  renew = false,
): Keys {
  const attempt = `${parent ?? ""} ${within ?? ""} ${name} ${text}`;
  const last = unanswered.get(attempt) ?? known;
  const keys =
    last && !(renew && tooOld(last))
      ? last
      : { key: newKey(), copyKey: newKey(), at: Date.now() };
  unanswered.set(attempt, keys);
  return keys;
}

/** Whether sending a new note again under `keys` could make a second one. */
export const tooOld = ({ at }: Keys): boolean =>
  at !== undefined && tooOldToRepeat(at);

/** How often a text is joined again because the note moved on meanwhile. */
const JOINS = 3;

const CONFLICT = "urn:stube:problem:conflict";

const conflictInFlight = (error: unknown): boolean =>
  error instanceof ProblemError &&
  error.status === 409 &&
  error.type === CONFLICT;

/** A broken transport or a proxy's own answer, after a keyed request may have reached the server. */
const ambiguous = (error: unknown): boolean => {
  if (!(error instanceof ProblemError)) return true;
  if (conflictInFlight(error)) return true;
  return (
    !error.type.startsWith("urn:stube:problem:") &&
    (error.status === 408 || error.status >= 500)
  );
};

function watched(api: ApiAccess): { api: ApiAccess; sent: () => boolean } {
  let sent = false;
  return {
    api: {
      ...api,
      fetch: (path, init = {}) => {
        const method = (init.method ?? "GET").toUpperCase();
        if (
          (method === "PUT" && path.endsWith("/content")) ||
          (method === "POST" && /^\/api\/files\/v1\/files(?:\?|$)/.test(path))
        )
          sent = true;
        return api.fetch(path, init);
      },
    },
    sent: () => sent,
  };
}

export async function save(
  api: ApiAccess,
  request: Request,
  texts: NoteTexts,
): Promise<Report> {
  const attempt = attemptOf(request);
  const keys = keysOf(request);
  // No window's signal: closing one must not stop a save the person asked for.
  const signal = new AbortController().signal;
  const link = watched(api);
  try {
    const report = await write(link.api, request, keys, texts.save, signal);
    unanswered.delete(attempt);
    return report;
  } catch (error) {
    if (!(transient(error) || conflictInFlight(error)))
      unanswered.delete(attempt);
    return refusal(error, link.sent(), texts.save);
  }
}

/**
 * Saves a draft as a new file in `parent`, or in the folder Notes in the person's Home. `within`
 * is the path of a folder in there, made with the file where it is missing.
 */
export async function saveCopy(
  api: ApiAccess,
  { parent, name, text, within }: New,
  texts: NoteTexts,
): Promise<Report> {
  const attempt = `${parent ?? ""} ${within ?? ""} ${name} ${text}`;
  const keys = newKeysOf({ parent, name, text, within }, undefined, true);
  // As in `save`.
  const signal = new AbortController().signal;
  const link = watched(api);
  try {
    let folder = parent ?? (await notesFolder(link.api, signal));
    for (const part of within?.split("/") ?? [])
      folder = await ensureFolder(link.api, folder, part, signal);
    const blob = await uploadText(link.api, text, signal);
    const written = await beside(
      link.api,
      { parent: folder, name, text },
      blob,
      keys.copyKey,
      signal,
    );
    unanswered.delete(attempt);
    return {
      message: texts.save.copied(
        written.name,
        !parent,
        written.base !== undefined,
      ),
      written,
    };
  } catch (error) {
    if (!(transient(error) || conflictInFlight(error)))
      unanswered.delete(attempt);
    return refused(error)
      ? { message: texts.save.noFolder, alone: true }
      : refusal(error, link.sent(), texts.save);
  }
}

async function notesFolder(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<string> {
  const home = (await listSpaces(api, signal)).find(
    (space) => space.kind === "home",
  );
  if (!home) throw new Error("No Home");
  return ensureFolder(api, home.root, "Notes", signal);
}

const refused = (error: unknown): boolean =>
  error instanceof ProblemError &&
  (error.status === 403 || error.status === 404);

async function uploadText(
  api: ApiAccess,
  text: string,
  signal: AbortSignal,
): Promise<string> {
  const content = new Blob([text], { type: "text/markdown" });
  const location = await createUpload(api, content.size, null, signal);
  const uploaded = await appendUpload(api, location, 0, content, true, signal);
  if (!("blake3" in uploaded)) throw new Error("The upload did not complete");
  return uploaded.blake3;
}

/** A new file; a taken name gets a number. */
async function beside(
  api: ApiAccess,
  {
    parent,
    name,
    text,
  }: { readonly parent: string; readonly name: string; readonly text: string },
  blob: string,
  key: string,
  signal: AbortSignal,
): Promise<NonNullable<Report["written"]>> {
  const copy = await createFile(
    api,
    { parent, name, blob, media_type: "text/markdown", on_conflict: "rename" },
    signal,
    key,
  );
  // The copy exists now; failing to read its version only means the next save is a copy too.
  const base = await holding(api, copy.id, text, signal).catch(() => undefined);
  return {
    base,
    name: copy.name,
    parent,
    copy: copy.id,
    modified_at: copy.modified_at,
  };
}

/** Replaces the contents while the file is at `etag`. */
async function put(
  api: ApiAccess,
  file: string,
  etag: string,
  blob: string,
  key: string,
  signal: AbortSignal,
): Promise<{ item: FileNode; etag: string | null }> {
  const { data, response } = await clientOf(api).PUT(
    "/api/files/v1/files/{id}/content",
    {
      params: {
        path: { id: pathId(file) },
        header: { "If-Match": etag, "Idempotency-Key": key },
      },
      body: { blob, media_type: "text/markdown" },
      signal,
    },
  );
  return { item: data as FileNode, etag: response.headers.get("etag") };
}

async function write(
  api: ApiAccess,
  { base, parent, name, text, join, reconcile }: Request,
  keys: { readonly key: string; readonly copyKey: string },
  t: NoteTexts["save"],
  signal: AbortSignal,
): Promise<Report> {
  const blob = await uploadText(api, text, signal);
  const saved = (
    next: Base | undefined,
    now: string,
    moved: boolean,
    modified_at?: string,
  ): Report => ({
    message: t.saved(now, moved),
    written: {
      base: next,
      name: now,
      ...(modified_at !== undefined && { modified_at }),
    },
  });
  if (!reconcile && base.etag) {
    try {
      const { item, etag } = await put(
        api,
        base.file,
        base.etag,
        blob,
        keys.key,
        signal,
      );
      return saved(
        etag ? { file: base.file, etag, text } : undefined,
        item.name,
        item.name !== name || (parent !== null && item.parent !== parent),
        item.modified_at,
      );
    } catch (error) {
      if (!(error instanceof ProblemError) || error.status !== 412) throw error;
    }
  }
  // The same text there means it is saved already: a lost reply, or the same edit elsewhere.
  const current = await holding(api, base.file, text, signal);
  if (current) return saved(current, name, false);
  if (join && base.text !== undefined) {
    const next = await together(
      api,
      { base, text, common: base.text, join },
      signal,
    );
    if (next) return saved(next, name, false);
  }
  const alone: Report = {
    message: t.changedAlone(name),
    alone: true,
  };
  if (parent === null) return alone;
  try {
    const written = await beside(
      api,
      { parent, name, text },
      blob,
      keys.copyKey,
      signal,
    );
    return {
      message: t.changedCopied(name, written.name, written.base !== undefined),
      written,
    };
  } catch (error) {
    if (refused(error)) return alone;
    throw error;
  }
}

/** Saves `text` with what somebody else changed in other lines, over the version that has it. */
async function together(
  api: ApiAccess,
  {
    base,
    text,
    common,
    join,
  }: Pick<Request, "base" | "text"> & {
    readonly common: string;
    readonly join: NonNullable<Request["join"]>;
  },
  signal: AbortSignal,
): Promise<Base | undefined> {
  for (let tries = 0; tries < JOINS; tries++) {
    const found = await readNote(api, base.file, signal);
    const theirs = found && exact(found.bytes);
    if (!found?.etag || theirs === undefined || theirs === null)
      return undefined;
    const both = await join(common, text, theirs);
    if (both === undefined || new Blob([both]).size > NOTE_LIMIT)
      return undefined;
    // An answer that was lost: the text is there already.
    if (both === theirs)
      return { file: base.file, etag: found.etag, text: both };
    try {
      const next = await put(
        api,
        base.file,
        found.etag,
        await uploadText(api, both, signal),
        newKey(),
        signal,
      );
      return next.etag
        ? { file: base.file, etag: next.etag, text: both }
        : await holding(api, base.file, both, signal);
    } catch (error) {
      if (!(error instanceof ProblemError) || error.status !== 412) throw error;
    }
  }
  return undefined;
}

function refusal(error: unknown, keyed: boolean, t: NoteTexts["save"]): Report {
  if (
    !(error instanceof ProblemError) ||
    transient(error) ||
    conflictInFlight(error)
  ) {
    return {
      message: t.unsure,
      why: t.unsureWhy,
      unsure: true,
      ...(keyed && ambiguous(error) && { unanswered: true }),
    };
  }
  const why =
    error.status === 404
      ? t.gone
      : error.status === 403
        ? t.viewOnly
        : error.type === INSUFFICIENT_STORAGE
          ? t.full(error)
          : t.other(error.title);
  return {
    message: t.refused(why),
    why,
    ...(error.type === INSUFFICIENT_STORAGE && { later: true as const }),
    ...(refused(error) && { denied: true as const }),
  };
}
