import { ProblemError, type ModuleContext, type Route } from "@stube/sdk";
import { swatches, type Swatch } from "@stube/ui";
import type { Fields } from "./form.ts";
import type { Occurrence } from "./month.ts";

export const base = "/api/calendar/v1/events";
const EVENT = "stube:calendar:event:";
/** The route while the form or an import is open, so that Back has a step to close it. */
export const FORM = "/form";

/** An event that a link names, and the day it names. */
export interface Link {
  id: string;
  day: string | undefined;
}
/** The link in a route, as search makes it: `/event/<id>?day=<day>`. */
export function linked({ path, query }: Route): Link | undefined {
  const id = /^\/event\/([0-9a-f-]{36})$/.exec(path)?.[1];
  if (!id) return undefined;
  const day = query.get("day") ?? "";
  const real = /^\d{4}-\d\d-\d\d$/.test(day) && Date.parse(day);
  return {
    id: EVENT + id,
    day: Number.isFinite(real) ? day : undefined,
  };
}

/** A calendar that this person can use. */
export interface Calendar {
  id: string;
  /** `added`: a person added it. `seen_by` says who sees it. */
  kind: "shared" | "private" | "added";
  name: string;
  /** The one that this person chose for themselves, else the calendar's. */
  colour: Swatch;
  /** The calendar's own, only when this person chose one for themselves. */
  calendar_colour?: Swatch;
  /** Whether this person hides it, on every device. A server from before that does not say. */
  hidden?: boolean;
  /** How many events are in it. */
  events: number;
  /** Whether this person can add, change and delete events there. */
  can_change: boolean;
  seen_by: "you" | "household" | "people";
  /** The other people who see it, when they are chosen ones and this person can change it. */
  people?: string[];
  /** The account that added it. None for the default ones, and for one whose owner has left. */
  owner?: string;
  /** It has no owner, and this person can become it. */
  can_take_over?: true;
  /** This person added it, so they can share, rename and delete it. */
  mine?: boolean;
  /** The name of its owner, when that is someone else and the name is known. */
  whose?: string;
  /** The names of `people`, as far as they are known. */
  named?: string[];
  /** The share that names this person, which they can end. */
  share?: string;
  /** Only for a deleted one: until when it can come back. */
  restorable_until?: string;
}
/** How many events are in it, in words. */
export const count = ({ events }: Calendar, locale: string) =>
  `${events.toLocaleString(locale)} ${events === 1 ? "event" : "events"}`;
/** The people who see a calendar that its owner shares with chosen ones. */
export function people({ people, named = [] }: Calendar) {
  if (!people) return "You and other people";
  const shown = named.slice(0, 3);
  const rest = people.length - shown.length;
  const others = `${String(rest)} other ${rest === 1 ? "person" : "people"}`;
  const all = ["You", ...shown, ...(rest ? [others] : [])];
  return `${all.slice(0, -1).join(", ")} and ${all.at(-1) ?? ""}`;
}
/** Someone else added it and is still its owner. */
export const ofOther = ({ owner, mine }: Calendar) =>
  owner !== undefined && !mine;
/** Somebody added it whose account is gone or who left for good. Nobody shares or renames it. */
export const ownerless = ({ kind, owner }: Calendar) =>
  kind === "added" && owner === undefined;
/** Adds the names of the people in it, by account ID, and the share with this person, by calendar. */
export function withPeople(
  place: Calendar,
  names: ReadonlyMap<string, string>,
  shares: ReadonlyMap<string, string>,
): Calendar {
  const { owner = "", people } = place;
  const whose = ofOther(place) ? names.get(owner) : undefined;
  const share = place.mine ? undefined : shares.get(place.id);
  return {
    ...place,
    ...(whose === undefined ? {} : { whose }),
    ...(share === undefined ? {} : { share }),
    ...(people ? { named: people.flatMap((id) => names.get(id) ?? []) } : {}),
  };
}
/** Who sees `what` there. */
export function audience(place: Calendar | undefined, what: string) {
  const more =
    place && ofOther(place) && place.can_change
      ? ` ${place.whose ?? "Its owner"} can share this calendar with more people.`
      : "";
  if (place?.seen_by === "you")
    return `Only you see ${what} in Stube. Whoever runs the server can reach the stored data.`;
  if (place?.seen_by === "people")
    return `${people(place)} can see ${what}.${more}`;
  // Everyone who sees Household can change it too.
  const change = place?.kind === "added" ? "" : " and change";
  return `Everyone in your household except guests can see${change} ${what}.${more}`;
}

/** For whom else a change there counts. */
export const alsoFor = (place: Calendar | undefined) =>
  place?.seen_by === "you"
    ? ""
    : place?.seen_by === "people"
      ? ", for everyone who sees this calendar"
      : ", for everyone in the household";

/** The custom properties with the colour of a calendar. Grey for one that is not known. */
export const colours = (place: Calendar | undefined) => {
  const known = swatches.find((name) => name === place?.colour);
  const name = `--swatch-${known ?? "grey"}`;
  return `--edge: var(${name}); --ground: var(${name}-soft)`;
};

const order = { private: 0, shared: 1, added: 2 };
/**
 * Their own calendar comes first: a new event starts there. The added ones come last. With
 * `deleted`, only those that they can bring back.
 */
export async function calendars(
  ctx: ModuleContext,
  deleted = false,
): Promise<Calendar[]> {
  const which = deleted ? "?deleted=true" : "";
  const answer = await request(ctx, "/api/calendar/v1/calendars" + which);
  const { items } = (await answer.json()) as { items: Calendar[] };
  return items
    .map((one) => ({
      ...one,
      mine: one.owner !== undefined && one.owner === ctx.session.accountId,
    }))
    .sort((a, b) => order[a.kind] - order[b.kind]);
}

/** After a refusal: the first of these that this person cannot change now, if Calendar still answers. */
export async function lost(ctx: ModuleContext, ...tried: (Calendar | undefined)[]) {
  try {
    const now = await calendars(ctx);
    return tried.find(
      (one) => one && !now.find(({ id }) => id === one.id)?.can_change,
    );
  } catch {
    return undefined;
  }
}

/** The ID in the answer to a change. The change is made, also when nobody can read the answer. */
export async function idIn(answer: Response) {
  const body = (await answer.json().catch(() => null)) as { id?: string } | null;
  return body?.id;
}

export async function request(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
  wait = 30_000,
) {
  // The page may be locked until the whole answer is there, so that wait has an end.
  const late = new AbortController();
  setTimeout(() => {
    late.abort();
  }, wait);
  const signals = [
    ctx.signal,
    late.signal,
    ...(init?.signal ? [init.signal] : []),
  ];
  const response = await ctx.api.fetch(path, {
    ...init,
    signal: AbortSignal.any(signals),
  });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response)
    );
  return response;
}

/**
 * The sign-in of this page ended. When another tab has signed in since, the server refuses
 * changes from here by their token.
 */
export const signedOut = (error: unknown) =>
  error instanceof ProblemError &&
  (error.status === 401 || error.type === "urn:stube:problem:web:csrf-failed");

/** An event, or one day of it, as the form opens it. */
export interface Opened {
  id: string;
  calendar: string;
  /** The day alone. None for the whole event. */
  recurrence: string | null;
  repeats: boolean;
  /** The day that the person chose it on, for the words of the form. */
  day: string;
  title: string;
  etag: string;
  /** None when these fields cannot say what the event is. */
  event: Fields | null;
  has_reminder: boolean;
}

/** Where a request about an event goes, or about the day of it that is open. */
export const path = ({ id }: Pick<Opened, "id">) =>
  base + "/" + id.slice(EVENT.length);
export const dayPath = (opened: Pick<Opened, "id" | "recurrence">) =>
  path(opened) +
  (opened.recurrence === null
    ? ""
    : "?" +
      new URLSearchParams({
        recurrence_id: opened.recurrence,
      }).toString());

type Asked = Pick<
  Opened,
  "id" | "calendar" | "recurrence" | "repeats" | "day" | "title"
>;

export async function read(ctx: ModuleContext, asked: Asked): Promise<Opened> {
  const { etag, event, has_reminder } = (await (
    await request(ctx, dayPath(asked))
  ).json()) as Pick<Opened, "etag" | "event" | "has_reminder">;
  const { title } = asked;
  return {
    ...asked,
    ...{ etag, event, has_reminder },
    title: event?.title === "" ? title : (event?.title ?? title),
  };
}

/** How a question before a move or a deletion ends. */
export type Outcome = "cancelled" | "done" | "changed" | "denied";

/** What to open for a row of the day list. */
export const asked = (row: Occurrence, whole: boolean): Asked => ({
  id: row.id,
  calendar: row.calendar,
  // A day without its series is still a day of its own.
  recurrence: whole ? null : row.recurrence_id,
  repeats: row.repeats,
  day: row.start.slice(0, 10),
  title: row.title || "Untitled",
});
