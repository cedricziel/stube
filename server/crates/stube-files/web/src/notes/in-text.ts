/** Searching in the text of the notes (notes-app D3a). */
import type { ApiAccess } from "@stube/sdk";
import { clientOf } from "../client.ts";

/** A piece of an excerpt, and whether it is what was searched for. */
export interface Piece {
  readonly text: string;
  readonly found: boolean;
}

export interface InText {
  readonly matches: readonly {
    readonly id: string;
    readonly pieces: readonly Piece[];
  }[];
  /** The server looked at its most matches, so there may be others. */
  readonly truncated: boolean;
}

/** The most letters before the first word found, so that it shows on a phone too. */
const LEAD = 40;

/**
 * What the server marks with `<b>` in an excerpt, as pieces of one line. The server cuts a long
 * excerpt anywhere, so the last mark may have no end and the last tag may be a part of one.
 */
export function excerpt(snippet: string): readonly Piece[] {
  const pieces = snippet
    .replace(/\s+/g, " ")
    .replace(/<\/?b?$/, "")
    .split(/<b>(.*?)(?:<\/b>|$)/)
    .map((text, at) => ({ text, found: at % 2 === 1 }));
  const lead = pieces[0]?.text ?? "";
  if (pieces.length > 1 && lead.length > LEAD) {
    const end = lead.slice(-LEAD);
    pieces[0] = { text: `… ${end.slice(end.indexOf(" ") + 1)}`, found: false };
  }
  return pieces.filter(({ text }) => text);
}

/** The files with text in `book` that hold `words`, the best first. */
export async function searchText(
  api: ApiAccess,
  book: string,
  words: string,
  signal: AbortSignal,
): Promise<InText> {
  const query = { q: words, folder: book, media: "text" };
  const { data } = await clientOf(api).GET("/api/files/v1/search", {
    params: { query },
    signal,
  });
  return {
    matches: data.items.map(({ id, snippet }) => ({
      id,
      pieces: excerpt(snippet),
    })),
    truncated: data.truncated,
  };
}
