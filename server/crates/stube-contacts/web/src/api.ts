import { ProblemError, type ModuleContext } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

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

/** An address book that this person can use. */
export type Book = Schemas["ContactBook"];
const names = { private: "Private", shared: "Household" };
export const nameOf = ({ kind, name }: Pick<Book, "kind" | "name">) =>
  kind === "added" ? name : names[kind];
/** Whether only this person sees what is in it. */
export const isMine = ({ kind }: Pick<Book, "kind">) => kind !== "shared";
export const count = ({ contacts }: Book, locale: string) =>
  `${contacts.toLocaleString(locale)} ${contacts === 1 ? "contact" : "contacts"}`;
/** The last part of an ID, which names an address book in a path. */
export const local = (id: string) => id.slice(id.lastIndexOf(":") + 1);

const BOOK = "stube:contacts:book:";
const ADDED = "stube:contacts:added:";
/** An address book in the route of a contact, and back. */
export const partOf = (id: string) =>
  (id.startsWith(ADDED) ? "added-" : "") + local(id);
export const bookOf = (part: string) =>
  part.startsWith("added-")
    ? ADDED + part.slice("added-".length)
    : BOOK + part;
const onlyYou =
  "Only you see this contact in Stube. Whoever runs the server can reach the stored data.";
/** Who sees a contact there. */
export const audience = {
  private: onlyYou,
  added: onlyYou,
  shared:
    "Everyone in your household except guests can see and change this contact.",
};

/** A contact in the list, which is in the order of `sort_name`. */
export type Row =
  paths["/api/contacts/v1/cards"]["get"]["responses"][200]["content"]["application/json"]["items"][number];
export type Entry = Schemas["ContactEntry"];
export type Address = Schemas["ContactAddress"];
export type Fields = Schemas["ContactFields"];
/** A whole contact in one revision. */
export type Card = Schemas["ContactCard"];

export const clientOf = (ctx: ModuleContext) => createApiClient<paths>(ctx.api);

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
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response)
    );
  return response;
}

const ranks = { private: 0, added: 1, shared: 2 };
/** Their private book comes first: a new contact starts there. */
export async function books(ctx: ModuleContext, deleted = false) {
  const { data } = await clientOf(ctx).GET("/api/contacts/v1/books", {
    ...(deleted ? { params: { query: { deleted } } } : {}),
    signal: within(ctx),
  });
  return data.items.sort(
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

/** How a question before a move or a deletion ends. */
export type Outcome =
  | { result: "cancelled" }
  | { result: "changed" }
  | { result: "gone" }
  | { result: "done"; moved?: Schemas["ContactMoved"] }
  | { result: "denied"; problem: ProblemError };
