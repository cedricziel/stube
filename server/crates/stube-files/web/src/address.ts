import type { NoteLink } from "./note-marks.ts";

/** An ordinary link to a file beside the note, by its relative address. */
export interface PathLink {
  readonly path: string;
  readonly heading?: string;
}

/**
 * What the relative address `url` names: a file, or a place in the same note. An escape that is
 * none stays as typed, as the server reads it.
 */
export function pathOf(url: string): PathLink | NoteLink | undefined {
  const [, typed = "", place = ""] =
    /^([^?#]*)(?:\?[^#]*)?(?:#(.*))?$/s.exec(url) ?? [];
  const read = (text: string): string =>
    text.replace(/(?:%[\da-f]{2})+/gi, decode);
  const path = read(typed);
  const heading = read(place);
  if (path) return { path, ...(heading && { heading }) };
  return typed || !heading ? undefined : { name: "", heading };
}

/** The name at the end of `path`. */
export const lastOf = (path: string): string =>
  path.split("/").filter(Boolean).at(-1) ?? path;

/** Where a link in a file leads, in the forms the web and Hub both follow. */
export function addressOf(
  url: string,
): { href: string; says: string } | "relative" | "unsafe" {
  let to: URL;
  try {
    to = new URL(url);
  } catch {
    return "relative";
  }
  if (to.protocol === "https:" || to.protocol === "http:")
    return to.username || to.password
      ? "unsafe"
      : { href: to.href, says: to.host };
  // A number or one address and nothing else: a mail link could name other recipients and a text.
  if (to.protocol === "tel:") {
    const number = decode(to.pathname).replace(/[^\d+]/g, "");
    return number ? { href: `tel:${number}`, says: number } : "unsafe";
  }
  if (to.protocol === "mailto:") {
    const address = decode(to.pathname);
    return /^[\w.+-]+@[\w.-]+$/.test(address)
      ? { href: `mailto:${address}`, says: address }
      : "unsafe";
  }
  return "unsafe";
}

export function decode(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return "";
  }
}
