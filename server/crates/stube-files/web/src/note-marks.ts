/** `[[links]]` between notes (notes-app D4). The server reads the same forms; `test/note-marks.json` holds both to them. */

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

/**
 * `value` in pieces of text and links. `typed` is what stands in the note for it: a `\` there
 * takes the meaning from a bracket, and the parser leaves it out of `value`.
 */
export function links(
  value: string,
  typed: string,
): readonly (string | NoteLink)[] {
  if (!value.includes("[[")) return [value];
  const escaped = [...typed.matchAll(TYPED)].map(([whole]) =>
    /\\[[\]]/.test(whole),
  );
  const pieces: (string | NoteLink)[] = [];
  let from = 0;
  for (const [at, match] of [...value.matchAll(LINK)].entries()) {
    const link = escaped[at] === false ? read(match) : undefined;
    if (!link) continue;
    if (match.index > from) pieces.push(value.slice(from, match.index));
    pieces.push(link);
    from = match.index + match[0].length;
  }
  if (from < value.length) pieces.push(value.slice(from));
  return pieces;
}

function read(match: RegExpExecArray): NoteLink | undefined {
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
