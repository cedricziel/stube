import { ProblemError, type ModuleContext } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { inPageLanguage } from "@stube/ui";
import { texts } from "./texts/index.ts";

export type Schemas = components["schemas"];

/** Which contact: its book and its name there. Without a book it is the shared one. */
export interface Ref {
  book?: string | undefined;
  href: string;
}
/** Whether a link names the contact by its global ID, as a search result does. */
export const isId = (href: string) => href.startsWith("stube:contacts:card:");
/** The parameters of a request about a contact. */
export const at = ({ book, href }: Ref) => ({
  path: { name: href },
  query: book ? { book } : {},
});

/** What a change carries. Every try has the same, so that it is made once. */
export interface Key {
  "Idempotency-Key": string;
}
export const newKey = (): Key => ({
  "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
});
/** A change of a contact in the revision that the person has seen. */
export const once = (card: Card, key: Key) => ({
  "If-Match": JSON.stringify(card.revision),
  ...key,
});

/** An address book that this person can use, and what this page adds to it. */
export type Book = Schemas["ContactBook"] & {
  /** This person added it, so they can share, rename and delete it. */
  mine?: boolean;
  /** The name of its owner, when that is someone else and the name is known. */
  whose?: string;
  /** The names of `people`, as far as they are known. */
  named?: string[];
  /** The share that names this person, which they can end. */
  share?: string;
};
export const nameOf = ({ kind, name }: Pick<Book, "kind" | "name">) =>
  kind === "added" ? name : texts().names[kind];
/** Whether only this person sees what is in it. */
export const isMine = ({ seen_by }: Pick<Book, "seen_by">) => seen_by === "you";
/** Somebody else added it and lets this person see it. */
export const ofOther = ({ kind, mine }: Book) => kind === "added" && !mine;
/** Its owner has left, and the others go on using it. */
export const ownerless = ({ kind, owner }: Pick<Book, "kind" | "owner">) =>
  kind === "added" && owner === undefined;
/** The people who see one that is shared with chosen people. */
export function people({ people, named = [] }: Book) {
  const t = texts().audience;
  if (!people) return t.unknown;
  const shown = named.slice(0, 3);
  return t.people(shown, people.length - shown.length);
}
/** Adds the names of the people in it, by account ID, and the share with this person, by book. */
export function withPeople(
  book: Book,
  names: ReadonlyMap<string, string>,
  shares: ReadonlyMap<string, string>,
): Book {
  const whose = ofOther(book) && book.owner ? names.get(book.owner) : undefined;
  const share = ofOther(book) ? shares.get(book.id) : undefined;
  return {
    ...book,
    ...(whose === undefined ? {} : { whose }),
    ...(share === undefined ? {} : { share }),
    ...(book.people
      ? { named: book.people.flatMap((id) => names.get(id) ?? []) }
      : {}),
  };
}
export const count = ({ contacts }: Book, locale: string) =>
  texts().count(contacts, contacts.toLocaleString(locale));
/** The last part of an ID, which names an address book in a path. */
export const local = (id: string) => id.slice(id.lastIndexOf(":") + 1);

const BOOK = "stube:contacts:book:";
const ADDED = "stube:contacts:added:";
/** An address book in the route of a contact, and back. */
export const partOf = (id: string) =>
  (id.startsWith(ADDED) ? "added-" : "") + local(id);
export const bookOf = (part: string) =>
  part.startsWith("added-") ? ADDED + part.slice("added-".length) : BOOK + part;
/** Who sees `what` there, and what this person can do with it. */
export function audience(
  book: Book | undefined,
  what: "contact" | "contacts" = "contact",
) {
  const t = texts().audience;
  const left =
    book && ownerless(book) ? t.left(book.can_take_over ?? false) : "";
  if (book?.seen_by === "you") return t.you(what) + left;
  const who =
    book?.seen_by === "people"
      ? t.chosen(people(book), what)
      : t.household(what, !book || book.kind === "shared");
  const only = book?.can_change === false ? t.onlyLook : "";
  const more =
    book && ofOther(book) && !left && book.can_change ? t.more(book.whose) : "";
  return who + only + more + left;
}

/** A contact in the list, which is in the order of `sort_name`. */
export type Row =
  paths["/api/contacts/v1/cards"]["get"]["responses"][200]["content"]["application/json"]["items"][number];
export type Entry = Schemas["ContactEntry"];
export type Address = Schemas["ContactAddress"];
export type Fields = Schemas["ContactFields"];
/** A whole contact in one revision. */
export type Card = Schemas["ContactCard"];

/** Why the server refused, in the language of the page. */
const refusal = async (response: Response) =>
  inPageLanguage(
    (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response),
  );

export const clientOf = (ctx: ModuleContext) =>
  createApiClient<paths>({
    fetch: async (path, init) => {
      const response = await ctx.api.fetch(path, init);
      if (!response.ok) throw await refusal(response);
      return response;
    },
  });

/** Every request ends, so that no view waits for ever. `wait` is in milliseconds. */
export const within = (
  ctx: ModuleContext,
  signal?: AbortSignal,
  wait = 30_000,
) =>
  AbortSignal.any([
    ctx.signal,
    AbortSignal.timeout(wait),
    ...(signal ? [signal] : []),
  ]);

/** Sends or reads a whole file; the client of the API document takes JSON only. */
export async function request(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
  /** The longest time for all of it, in milliseconds. */
  wait = 30_000,
) {
  const response = await ctx.api.fetch(path, {
    ...init,
    signal: within(ctx, init?.signal ?? undefined, wait),
  });
  if (!response.ok) throw await refusal(response);
  return response;
}

const ranks = { private: 0, added: 1, shared: 2 };
/** Their private book comes first: a new contact starts there. */
export async function books(ctx: ModuleContext, deleted = false) {
  const { data } = await clientOf(ctx).GET("/api/contacts/v1/books", {
    ...(deleted ? { params: { query: { deleted } } } : {}),
    signal: within(ctx),
  });
  const { accountId } = ctx.session;
  const all: Book[] = data.items.map((book) => ({
    ...book,
    mine: book.owner !== undefined && book.owner === accountId,
  }));
  return all.sort(
    (a, b) =>
      ranks[a.kind] - ranks[b.kind] || nameOf(a).localeCompare(nameOf(b)),
  );
}

export async function read(ctx: ModuleContext, contact: Ref): Promise<Card> {
  const { data } = await clientOf(ctx).GET("/api/contacts/v1/cards/{name}", {
    params: at(contact),
    signal: within(ctx),
  });
  return data;
}

/** Where the picture is. The revision only makes the address change with it. */
export const photoOf = (
  ctx: ModuleContext,
  row: Pick<Row, "book" | "href" | "revision" | "has_photo">,
) =>
  row.has_photo
    ? ctx.api.mediaUrl(
        // eslint-disable-next-line stube/generated-client -- the address of a picture
        `/api/contacts/v1/cards/${encodeURIComponent(row.href)}/photo?book=${row.book}&revision=${row.revision}`,
      )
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

/** How the list of one address book's deleted contacts ended. */
export type RecentOutcome =
  | { result: "closed" }
  | { result: "restored" }
  | { result: "gone" }
  | { result: "denied"; problem: ProblemError };

/** How a question before a move or a deletion ends. */
export type Outcome =
  | { result: "cancelled" }
  | { result: "changed" }
  | { result: "gone" }
  | { result: "done"; moved?: Schemas["ContactMoved"] }
  | { result: "denied"; problem: ProblemError };
