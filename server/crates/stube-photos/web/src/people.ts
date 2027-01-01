import { ProblemError, type ApiAccess } from "@stube/sdk";
import { clientOf, idempotent, type Schemas } from "./client.ts";
import { idUnder } from "./routes.ts";
import { said } from "./texts/index.ts";
import { localId } from "./timeline.ts";

export type Person = Schemas["PhotosPerson"];

export interface PeoplePage {
  readonly items: readonly Person[];
  /** The cursor of the next page; null on the last page. */
  readonly nextCursor: string | null;
}

/** The module-relative route of the People screen. */
export const PEOPLE_PATH = "/people";

const PERSON_PATH = "/person";
const PERSON_ID =
  /^stube:photos:person:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** The most characters a name has. */
export const MAX_NAME = 100;

export const personPath = (id: string): string =>
  `${PERSON_PATH}/${encodeURIComponent(id)}`;

/** The person whose photos `path` shows; `null` for every other path, `undefined` for no person's id. */
export const parsePersonRoute = (path: string): string | null | undefined =>
  idUnder(path, PERSON_PATH, PERSON_ID);

/** Whether the household lets Stube recognise faces; an older server never does. */
export async function facesAreOn(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<boolean> {
  const { data } = await clientOf(api).GET("/api/photos/v1/status", { signal });
  return data.intelligence?.faces?.enabled ?? false;
}

/** One page of the people in photos the caller sees, those in the most photos first; the hidden ones too with `hidden`. */
export async function listPeople(
  api: ApiAccess,
  cursor: string | null,
  signal: AbortSignal,
  hidden = false,
): Promise<PeoplePage> {
  const { data } = await clientOf(api).GET("/api/photos/v1/persons", {
    params: {
      query: {
        ...(cursor ? { cursor } : {}),
        ...(hidden ? { include_hidden: true } : {}),
      },
    },
    signal,
    failure: said("The people could not be loaded"),
  });
  return { items: data.items, nextCursor: data.next_cursor ?? null };
}

/** How reading a person again went. */
export type Reread = "read" | "gone" | "failed";

export async function readPerson(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<Person> {
  const { data } = await clientOf(api).GET("/api/photos/v1/persons/{id}", {
    params: { path: { id: localId(id) } },
    signal,
    failure: said("The person could not be loaded"),
  });
  return data;
}

/** Names `person` as last read, or takes the name away; the server refuses it after another change. */
export async function namePerson(
  api: ApiAccess,
  person: Person,
  name: string | null,
  key: string,
  signal: AbortSignal,
): Promise<Person> {
  const { data } = await clientOf(api).PATCH("/api/photos/v1/persons/{id}", {
    params: {
      path: { id: localId(person.id) },
      header: {
        "If-Match": `"${String(person.revision)}"`,
        ...idempotent(key),
      },
    },
    body: { name },
    signal,
    failure: said("The name could not be saved"),
  });
  return data;
}

/** Leaves `person` out of the People screen for the whole household, or brings them back. */
export async function hidePerson(
  api: ApiAccess,
  person: Person,
  hidden: boolean,
  key: string,
  signal: AbortSignal,
): Promise<Person> {
  const { data } = await clientOf(api).PATCH("/api/photos/v1/persons/{id}", {
    params: {
      path: { id: localId(person.id) },
      header: {
        "If-Match": `"${String(person.revision)}"`,
        ...idempotent(key),
      },
    },
    body: { hidden },
    signal,
  });
  return data;
}

/** Gives all faces of `other` to `person`; `other` is gone afterwards. */
export async function mergePeople(
  api: ApiAccess,
  person: Person,
  other: Person,
  key: string,
  signal: AbortSignal,
): Promise<Person> {
  const { data } = await clientOf(api).POST(
    "/api/photos/v1/persons/{id}/merge",
    {
      params: { path: { id: localId(person.id) }, header: idempotent(key) },
      body: { sources: [other.id] },
      signal,
    },
  );
  return data;
}

/** Takes `person` off the photos `assets`, and every copy of them that the member sees, for good. */
export async function takeOff(
  api: ApiAccess,
  person: string,
  assets: readonly string[],
  key: string,
  signal: AbortSignal,
): Promise<void> {
  await clientOf(api).POST("/api/photos/v1/persons/{id}/assets/remove", {
    params: { path: { id: localId(person) }, header: idempotent(key) },
    body: { assets: [...assets] },
    signal,
  });
}

export const isProblem = (error: unknown, status: number): boolean =>
  error instanceof ProblemError && error.status === status;

/** The picture of a person: the clearest face that the caller sees. */
export const faceUrl = (api: ApiAccess, person: Person): string =>
  api.mediaUrl(
    // eslint-disable-next-line stube/generated-client -- the address of a picture
    `/api/photos/v1/faces/${encodeURIComponent(localId(person.cover.face))}/thumbnail?size=320`,
  );
