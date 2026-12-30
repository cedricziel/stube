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

/** What a change of a contact carries. Every try has the same, so that it is made once. */
export interface Once {
  "If-Match": string;
  "Idempotency-Key": string;
}

/** An address book that this person can use. */
export type Book = Schemas["ContactBook"];
export const names = {
  private: "Private",
  shared: "Household",
  added: "Added book",
};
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

/** Their own book comes first: a new contact starts there. */
export async function books(ctx: ModuleContext) {
  const { data } = await clientOf(ctx).GET("/api/contacts/v1/books", {
    signal: within(ctx),
  });
  return data.items.sort((a, b) => a.kind.localeCompare(b.kind));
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
