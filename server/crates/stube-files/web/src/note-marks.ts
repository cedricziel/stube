/** `[[links]]` between notes and `#tags` (notes-app D4). The server reads the same forms; `test/note-marks.json` holds both to them. */

export interface NoteLink {
  /** The name or the end of a path, as written; empty for a place in the same note. */
  readonly name: string;
  readonly heading?: string;
  /** Words to show in place of the name. */
  readonly text?: string;
  readonly embed?: true;
}

const LINK = /(!?)\[\[([^[\]|#\n]*)(?:#([^[\]|\n]*))?(?:\|([^[\]\n]*))?\]\]/g;

/** The same in the note as typed, where a `\` may stand before a bracket. */
const TYPED = /!?\\?\[\\?\[[^[\]\n]*\]\\?\]/g;

export interface NoteTag {
  /** Without `#`. */
  readonly tag: string;
}

export type Piece = string | NoteLink | NoteTag;

const TAG = /(?<!\S)#([\p{Alphabetic}\p{N}\-_][\p{Alphabetic}\p{N}\-_/]*)/gu;

/**
 * `value` in pieces of text, links and tags. `typed` is what stands in the note for it, and
 * `before` the sign in front: a `\` there takes the meaning from a bracket or a `#`, and the
 * parser leaves it out of `value`.
 */
export function marks(
  value: string,
  typed: string,
  before: string,
): readonly Piece[] {
  const pieces: Piece[] = [];
  const signs = signsBefore(value, typed, before);
  let from = 0;
  const add = (start: number, end: number): void => {
    if (end > start) pieces.push(value.slice(start, end));
  };
  const text = (end: number): void => {
    let done = from;
    for (const found of value.slice(from, end).matchAll(TAG)) {
      const start = found.index + from;
      const tag = tagOf(found[1] ?? "");
      const sign = signs?.[value.slice(0, start).split("#").length - 1];
      if (tag === undefined || sign === undefined || /\S/.test(sign)) continue;
      add(done, start);
      pieces.push({ tag });
      done = start + found[0].replace(/\/+$/, "").length;
    }
    add(done, end);
  };
  if (value.includes("[[")) {
    const escaped = [...typed.matchAll(TYPED)].map(([whole]) =>
      /\\[[\]]/.test(whole),
    );
    for (const [at, match] of [...value.matchAll(LINK)].entries()) {
      const link = escaped[at] === false ? read(match) : undefined;
      if (!link) continue;
      text(match.index);
      pieces.push(link);
      from = match.index + match[0].length;
    }
  }
  text(value.length);
  return pieces;
}

/** What stands in the note before each `#` of `value`; nothing when they cannot be told apart. */
function signsBefore(
  value: string,
  typed: string,
  before: string,
): readonly string[] | undefined {
  if (!value.includes("#")) return undefined;
  const signs = [...typed.matchAll(/#/g)].map(
    ({ index }) => typed[index - 1] ?? before,
  );
  return signs.length === value.split("#").length - 1 ? signs : undefined;
}

/** The tag in what follows a `#`, unless it is a number or has an empty part. */
export function tagOf(typed: string): string | undefined {
  const tag = typed.replace(/\/+$/, "");
  return /^[\p{N}/]*$/u.test(tag) || tag.includes("//") ? undefined : tag;
}

/** The link that `match` of `LINK` names. */
export function read(match: RegExpExecArray): NoteLink | undefined {
  const name = match[2]?.trim() ?? "";
  const heading = match[3]?.trim();
  const text = match[4]?.trim();
  if (!name && !heading) return undefined;
  return {
    name,
    ...(heading && { heading }),
    ...(text && { text }),
    ...(match[1] && { embed: true }),
  };
}
