import { ProblemError, type ModuleContext } from "@stube/sdk";

export const base = "/api/contacts/v1/cards";
export const path = (href: string) => base + "/" + encodeURIComponent(href);

/** An address book that this person can use. */
export interface Book {
  id: string;
  kind: "shared" | "private";
}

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
) {
  const response = await ctx.api.fetch(path, {
    ...init,
    signal: AbortSignal.any([ctx.signal, AbortSignal.timeout(30_000)]),
  });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response)
    );
  return response;
}

export const books = async (ctx: ModuleContext) =>
  (
    (await (await request(ctx, "/api/contacts/v1/books")).json()) as {
      items: Book[];
    }
  ).items;

export const read = async (ctx: ModuleContext, href: string) =>
  (await (await request(ctx, path(href))).json()) as Card;

/** Where the picture is. The revision only makes the address change with it. */
export const photoOf = (
  ctx: ModuleContext,
  { href, revision, has_photo }: Pick<Row, "href" | "revision" | "has_photo">,
) =>
  has_photo
    ? ctx.api.mediaUrl(`${path(href)}/photo?revision=${revision}`)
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
