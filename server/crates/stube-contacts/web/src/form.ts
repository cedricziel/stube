import type { ProblemError } from "@stube/sdk";
import type { Address, Entry, Fields, Schemas } from "./api.ts";
import { addressLines, dayInWords, labelWord } from "./words.ts";

/** How the form ends. */
export type Result = "saved" | "imported" | "closed" | "gone" | "denied";

/** The choice in a label list that asks for own words. */
export const OWN = "own";

/** What every entry of a list has. `key` names its row in the form. */
interface Labelled {
  key: number;
  /** The saved entry that it is. A new one has none. */
  id?: number;
  /** A known label, none, or [`OWN`] with the words in `words`. */
  label: string;
  words: string;
  /** Another app saved it in a form that Stube keeps but cannot change. */
  readable: boolean;
  /** Saved without a value. It stays until someone fills it in or removes the row. */
  blank?: boolean;
}
export interface EntryDraft extends Labelled {
  value: string;
}
export const parts = [
  "street",
  "extended",
  "po_box",
  "postal_code",
  "city",
  "region",
  "country",
] as const;
export type Part = (typeof parts)[number];
export interface PlaceDraft extends Labelled, Record<Part, string> {}

export interface Draft {
  first_name: string;
  last_name: string;
  prefix: string;
  middle_name: string;
  suffix: string;
  /** The name in lists, when it is not simply made of the others. */
  name: string;
  company: string;
  job_title: string;
  phones: EntryDraft[];
  emails: EntryDraft[];
  addresses: PlaceDraft[];
  day: string;
  month: string;
  year: string;
  notes: string;
  /** The address of a newly chosen picture, or empty when the saved one goes away. */
  photo: string | undefined;
}
type List = "phones" | "emails" | "addresses";
type Text = Exclude<keyof Draft, List | "day" | "month" | "year" | "photo">;

const texts: Record<Text, string> = {
  first_name: "First name",
  last_name: "Last name",
  prefix: "Title before the name",
  middle_name: "Middle name",
  suffix: "Suffix",
  name: "Shown as",
  company: "Company",
  job_title: "Job title",
  notes: "Notes",
};

let keys = 0;
/** A label that the list has, or own words. */
function labelled(label: string | null | undefined, known: readonly string[]) {
  const own = label != null && !known.includes(label);
  return { label: own ? OWN : (label ?? ""), words: own ? label : "" };
}
export const newEntry = (label: string): EntryDraft => ({
  key: ++keys,
  label,
  words: "",
  value: "",
  readable: true,
});
export const newPlace = (label: string): PlaceDraft => ({
  ...newEntry(label),
  street: "",
  extended: "",
  po_box: "",
  postal_code: "",
  city: "",
  region: "",
  country: "",
});

/** Whether the shown name is made of the others, so that it follows them. */
export function follows({
  name,
  prefix,
  first_name: first,
  middle_name: middle,
  last_name: last,
  suffix,
}: Pick<
  Fields,
  "name" | "prefix" | "first_name" | "middle_name" | "last_name" | "suffix"
>) {
  const orders = [
    [prefix, first, middle, last, suffix],
    [prefix, last, first, middle, suffix],
    [last && last + ",", prefix, first, middle, suffix],
  ];
  const made = (parts: string[], left: string[]) =>
    parts.filter((part) => part && !left.includes(part)).join(" ");
  const optional = [prefix, middle, suffix];
  return orders.some((order) =>
    Array.from({ length: 8 }, (_, way) =>
      made(
        order,
        optional.filter((_, bit) => way & (1 << bit)),
      ),
    ).includes(name),
  );
}

export const emptyDraft = (
  phoneLabels: readonly string[],
  placeLabels: readonly string[],
): Draft => ({
  first_name: "",
  last_name: "",
  prefix: "",
  middle_name: "",
  suffix: "",
  name: "",
  company: "",
  job_title: "",
  phones: [newEntry(phoneLabels[0] ?? "")],
  emails: [newEntry(placeLabels[0] ?? "")],
  addresses: [],
  day: "",
  month: "",
  year: "",
  notes: "",
  photo: undefined,
});

export function draftOf(
  contact: Fields,
  phoneLabels: readonly string[],
  placeLabels: readonly string[],
): Draft {
  const { first_name, last_name, prefix, middle_name, suffix } = contact;
  const entry = (known: readonly string[]) => (entry: Entry) => ({
    ...entry,
    ...labelled(entry.label, known),
    key: ++keys,
    blank: entry.readable && !entry.value.trim(),
  });
  const date = /^(\d{4}|-)-(\d\d)-(\d\d)$/.exec(contact.birthday ?? "");
  const [, year = "", month = "", day = ""] = date ?? [];
  return {
    ...{ first_name, last_name, prefix, middle_name, suffix },
    name: follows(contact) ? "" : contact.name,
    company: contact.company ?? "",
    job_title: contact.job_title ?? "",
    phones: contact.phones.map(entry(phoneLabels)),
    emails: contact.emails.map(entry(placeLabels)),
    addresses: contact.addresses.map((place) => ({
      ...place,
      ...labelled(place.label, placeLabels),
      key: ++keys,
      blank: place.readable && isEmpty(place),
    })),
    day: day && String(Number(day)),
    month: month && String(Number(month)),
    year: year === "-" ? "" : year,
    notes: contact.notes ?? "",
    photo: undefined,
  };
}

const labelOf = ({ label, words }: Labelled) =>
  label === OWN ? words.trim() : label;

const isEmpty = (row: Pick<EntryDraft, "value"> | Record<Part, string>) =>
  "city" in row ? parts.every((part) => !row[part].trim()) : !row.value.trim();

/** A list without the rows that nobody filled in. An emptied entry is a removed one. */
const filled = {
  phones: ({ phones }: Draft) => phones.filter(stays),
  emails: ({ emails }: Draft) => emails.filter(stays),
  addresses: ({ addresses }: Draft) => addresses.filter(stays),
};
function stays(row: EntryDraft | PlaceDraft) {
  return row.blank === true || says(row);
}
const says = (row: EntryDraft | PlaceDraft) => !row.readable || !isEmpty(row);

/** The birthday as the server takes it. Empty for none, and undefined when it is no day. */
export function birthdayOf({ day, month, year }: Draft) {
  const [d, m, y] = [day, month, year].map((part) => part.trim());
  if (!d && !m && !y) return "";
  if (!d || !m || !/^\d{1,2}$/.test(d) || (y && !/^\d{4}$/.test(y))) return;
  // A leap year, so that February 29 is a day of it.
  const date = new Date(0);
  date.setUTCFullYear(Number(y ?? "") || 2000, Number(m) - 1, Number(d));
  if (date.getUTCDate() !== Number(d)) return;
  const text = `${m.padStart(2, "0")}-${d.padStart(2, "0")}`;
  return y ? `${y}-${text}` : `--${text}`;
}

const isText = (key: string): key is Text => key in texts;
const keysOf = <T extends object>(of: T) => Object.keys(of) as (keyof T)[];

/** Only what differs from what the form showed first. The rest keeps every byte. */
export function changesOf(before: Draft, draft: Draft) {
  const body: Schemas["ContactChange"] = {};
  for (const key of keysOf(texts))
    if (draft[key].trim() !== before[key].trim()) body[key] = draft[key].trim();
  if (birthdayOf(draft) !== birthdayOf(before))
    body.birthday = birthdayOf(draft) ?? "";
  for (const list of ["phones", "emails"] as const) {
    const rows = filled[list](draft).map((row) =>
      sent(row, before[list], ["value"]),
    );
    if (differs(rows, before[list])) body[list] = rows;
  }
  const rows = filled
    .addresses(draft)
    .map((row) => sent(row, before.addresses, parts));
  if (differs(rows, before.addresses)) body.addresses = rows;
  if (draft.photo !== undefined)
    // Only the base64 text of the address.
    body.photo = draft.photo.slice(draft.photo.indexOf(",") + 1);
  return body;
}

/** A row with its id and what changed in it, or a new one with everything it has. */
function sent<T extends Labelled, K extends string & keyof T>(
  row: T,
  olds: T[],
  names: readonly K[],
) {
  const old = olds.find(({ id, key }) => id !== undefined && key === row.key);
  const text = (row: T, name: K) => String(row[name]).trim();
  const label = labelOf(row);
  const values = names
    .filter((name) => text(row, name) !== (old ? text(old, name) : ""))
    .map((name) => [name, text(row, name)]);
  return {
    ...(old?.id === undefined ? {} : { id: old.id }),
    ...(label === (old ? labelOf(old) : "") ? {} : { label }),
    ...(Object.fromEntries(values) as Partial<Record<K, string>>),
  };
}
/** The rows of an untouched list are only the ids that it had. A new contact has none. */
const differs = (rows: object[], olds: Labelled[]) =>
  rows.some((row) => Object.keys(row).join() !== "id") ||
  rows.length !== olds.filter(({ id }) => id !== undefined).length;

/** What is wrong, by the field or by the row and part that shows it. */
export type Problems = Record<string, string>;
export const at = (row: Labelled, part: string) => `${String(row.key)}/${part}`;

export function check(draft: Draft): Problems {
  const named =
    [draft.first_name, draft.last_name, draft.name, draft.company].some(
      (text) => text.trim(),
    ) || [...draft.phones, ...draft.emails].some(says);
  return {
    ...(named
      ? {}
      : {
          first_name: "Enter a name, a company, a number or an email address.",
        }),
    ...(birthdayOf(draft) === undefined
      ? {
          birthday:
            "Choose a day and a month that exist. The year can stay empty, or has four digits.",
        }
      : {}),
  };
}

/** Puts the server's answer where the form shows it. The rest is for the end of the form. */
export function refusalOf({ errors }: ProblemError, draft: Draft) {
  const problems: Problems = {};
  const others: string[] = [];
  for (const { pointer, detail } of errors) {
    const [, field = "", index, part = "value"] = pointer.split("/");
    const list = ["phones", "emails", "addresses"].includes(field)
      ? filled[field as List](draft)
      : undefined;
    const row = index === undefined ? undefined : list?.[Number(index)];
    const known = ["birthday", "photo"].includes(field) || isText(field);
    // What is wrong with a whole address is shown at its first part.
    const shown = field === "addresses" && part === "value" ? "street" : part;
    if (row && ["value", "label", ...parts].includes(shown))
      problems[at(row, shown)] = detail;
    else if (known) problems[field] = detail;
    else others.push(detail);
  }
  return { problems, others };
}

/** What a person entered, as they would read it. */
export function inWords(
  before: Draft,
  draft: Draft,
  locale: string,
): [string, string][] {
  const changes = changesOf(before, draft);
  const none = "(removed)";
  const words: [string, string][] = keysOf(texts)
    .filter((key) => key in changes)
    .map((key) => [texts[key], draft[key].trim() || none]);
  const listed = <T extends EntryDraft | PlaceDraft>(
    list: List,
    title: string,
    rows: T[],
    text: (row: T) => string,
  ) => {
    if (!(list in changes)) return;
    const lines = rows
      .filter((row) => row.readable && !isEmpty(row))
      .map((row) => {
        const label = labelWord(labelOf(row) || null, "");
        return (label && label + ": ") + text(row);
      });
    words.push([title, lines.join("\n") || none]);
  };
  listed("phones", "Phone numbers", filled.phones(draft), (row) => row.value);
  listed("emails", "Email addresses", filled.emails(draft), (row) => row.value);
  listed("addresses", "Addresses", filled.addresses(draft), (row) =>
    addressLines(row as unknown as Address, locale).join(", "),
  );
  if ("birthday" in changes)
    words.push([
      "Birthday",
      dayInWords(birthdayOf(draft) ?? "", locale) || none,
    ]);
  if (draft.photo !== undefined)
    words.push(["Photo", draft.photo ? "A new picture" : none]);
  return words;
}
