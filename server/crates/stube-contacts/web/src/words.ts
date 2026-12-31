import type { Address } from "./api.ts";
import { texts } from "./texts/index.ts";

/** Labels with a meaning of their own. Any other label is the person's own words. */
export const phoneLabels = [
  "mobile",
  "home",
  "work",
  "main",
  "home fax",
  "work fax",
  "fax",
  "pager",
  "other",
] as const;
export const placeLabels = ["home", "work", "other"];

const capital = (text: string) =>
  text.charAt(0).toLocaleUpperCase() + text.slice(1);

const isKnown = (label: string): label is (typeof phoneLabels)[number] =>
  (phoneLabels as readonly string[]).includes(label);

/** A label as people read it. Without one, what the entry is. */
export const labelWord = (label: string | null | undefined, what: string) =>
  label == null ? what : isKnown(label) ? texts().labels[label] : label;

/** What another app saved, or a field that Stube cannot read, by the server's word for it. */
export function kindWord(kind: string) {
  const known: Partial<Record<string, string>> = texts().contact.kinds;
  const word = kind.replace("_", " ");
  return known[word] ?? capital(word);
}

/** `1985-04-12`, or `--04-12` without a year, as a date in words. */
export function dayInWords(day: string, locale: string) {
  const known = !day.startsWith("--");
  // A leap year, so that February 29 is a day of it.
  const date = new Date((known ? day : "2000" + day.slice(1)) + "T00:00:00Z");
  if (Number.isNaN(date.getTime())) return day;
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "long",
    ...(known ? { year: "numeric" } : {}),
    timeZone: "UTC",
  }).format(date);
}

/** An address in the lines of an envelope. */
export function addressLines(address: Address, locale: string) {
  const { po_box, extended, street, city, region, postal_code } = address;
  const joined = (parts: string[], by: string) =>
    parts.filter(Boolean).join(by);
  const town = locale.startsWith("en")
    ? [joined([city, joined([region, postal_code], " ")], ", ")]
    : [joined([postal_code, city], " "), region];
  return [
    ...street.split("\n"),
    extended,
    po_box,
    ...town,
    address.country,
  ].filter(Boolean);
}

/** The address of a call, or none when it is not clear which digits to dial. */
export function callOf(number: string) {
  // Two numbers, or a number with a pause and more digits after it.
  if (/[,;]|\s\/|\/\s/.test(number)) return;
  // "+49 (0)30" is dialled without the zero. An extension is asked for in words.
  const [main = "", ...rest] = number
    .replace(/^(\s*\+.*?)\(0\)/, "$1")
    .split(/\s*(?:ext\.?|x)\s*(?=\d+\s*$)/i);
  if (rest.length > 1 || /\p{L}/u.test(main) || !/\d/.test(main)) return;
  return "tel:" + encodeURIComponent(main.replace(/[^\d+*#]/g, ""));
}

export const mailOf = (address: string) =>
  /^[^\s@]+@[^\s@]+$/.test(address)
    ? "mailto:" + encodeURIComponent(address).replace("%40", "@")
    : undefined;

const first = (text: string) => /^./u.exec(text)?.[0] ?? "";

/** The first letters of a name, for people without a picture. */
export function initials(name: string) {
  const all = name.split(/\s+/).filter((word) => /^[\p{L}\p{N}]/u.test(word));
  // "Dr. Ada Example Jr." is AE.
  const own = all.filter((word) => !/.\.$/.test(word));
  const words = own.length ? own : all;
  const ends = words.length > 1 ? [words[0], words.at(-1)] : words;
  return ends
    .map((word) => first(word ?? ""))
    .join("")
    .toLocaleUpperCase();
}

/** The heading that a name is under in the list. */
export function letterOf(name: string) {
  const letter = first(name.normalize("NFD")).toLocaleUpperCase();
  return /\p{L}/u.test(letter) ? letter : "#";
}
