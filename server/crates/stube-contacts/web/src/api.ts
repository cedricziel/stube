import { ProblemError, type ModuleContext } from "@stube/sdk";

export const base = "/api/contacts/v1/cards";
/** Which contact: its book and its name there. Without a book it is the shared one. */
export interface Ref {
  book?: string | undefined;
  href: string;
}
/** Whether a link names the contact by its global ID, as a search result does. */
export const isId = (href: string) => href.startsWith("stube:contacts:card:");
/** Where a request about a contact goes, or about the part of it at `end`. */
export const path = ({ book, href }: Ref, end = "") =>
  `${base}/${encodeURIComponent(href)}${end}` + (book ? `?book=${book}` : "");

/** An address book that this person can use. */
export interface Book {
  id: string;
  kind: "shared" | "private";
}
export const names = { private: "Private", shared: "Household" };
/** Who sees a contact there. */
export const audience = {
  private:
    "Only you see this contact in Stube. Whoever runs the server can reach the stored data.",
  shared:
    "Everyone in your household except guests can see and change this contact.",
};

/** A contact in the list. */
export interface Row {
  /** The address book that it is in. */
  book: string;
  href: string;
  revision: string;
  name: string;
  /** The name without its title. The list is in this order. */
  sort_name: string;
  phone: string | null;
  phones: string[];
  emails: string[];
  company: string | null;
  has_photo: boolean;
}

export interface Entry {
  id: number;
  value: string;
  label: string | null;
  readable: boolean;
}
export interface Address {
  id: number;
  label: string | null;
  po_box: string;
  extended: string;
  street: string;
  city: string;
  region: string;
  postal_code: string;
  country: string;
  readable: boolean;
}
export interface Fields {
  name: string;
  prefix: string;
  first_name: string;
  middle_name: string;
  last_name: string;
  suffix: string;
  phones: Entry[];
  emails: Entry[];
  addresses: Address[];
  birthday: string | null;
  company: string | null;
  job_title: string | null;
  notes: string | null;
  has_photo: boolean;
  extras: { kind: string; label: string | null; value: string }[];
  unreadable: string[];
}
/** A whole contact in one revision. */
export interface Card {
  book: string;
  href: string;
  revision: string;
  contact: Fields;
}

/** Every request ends, so that no view waits for ever. */
export async function request(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
  /** The longest time for all of it, in milliseconds. */
  wait = 30_000,
) {
  const ends = [ctx.signal, AbortSignal.timeout(wait)];
  if (init?.signal) ends.push(init.signal);
  const response = await ctx.api.fetch(path, {
    ...init,
    signal: AbortSignal.any(ends),
  });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response)
    );
  return response;
}

/** Their own book comes first: a new contact starts there. */
export async function books(ctx: ModuleContext) {
  const answer = await request(ctx, "/api/contacts/v1/books");
  const { items } = (await answer.json()) as { items: Book[] };
  return items.sort((a, b) => a.kind.localeCompare(b.kind));
}

export const read = async (ctx: ModuleContext, contact: Ref) =>
  (await (await request(ctx, path(contact))).json()) as Card;

/** Where the picture is. The revision only makes the address change with it. */
export const photoOf = (
  ctx: ModuleContext,
  row: Pick<Row, "book" | "href" | "revision" | "has_photo">,
) =>
  row.has_photo
    ? ctx.api.mediaUrl(`${path(row, "/photo")}&revision=${row.revision}`)
    : undefined;

/** What to show for a failure, also when no answer came. */
export const problemOf = (error: unknown, title: string) =>
  error instanceof ProblemError
    ? error
    : new ProblemError({ title }, new Response(null, { status: 503 }));

/** The person may not see the contacts any more. */
export const denied = (error: unknown): error is ProblemError =>
  error instanceof ProblemError && [401, 403].includes(error.status);

/**
 * The sign-in of this page ended. When another tab has signed in since, the server refuses
 * changes from here by their token.
 */
export const signedOut = (error: unknown) =>
  error instanceof ProblemError &&
  (error.status === 401 || error.type === "urn:stube:problem:web:csrf-failed");

/** How a question before a move or a deletion ends. */
export type Outcome =
  | { result: "cancelled" }
  | { result: "changed" }
  | { result: "gone" }
  | { result: "done"; answer: Response }
  | { result: "denied"; problem: ProblemError };
