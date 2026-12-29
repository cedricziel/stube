import { ProblemError, type ModuleContext } from "@stube/sdk";
import { swatches, type Swatch } from "@stube/ui";
import type { Fields } from "./form.ts";
import type { Occurrence } from "./month.ts";

export const base = "/api/calendar/v1/events";
/** The route while the form or an import is open, so that Back has a step to close it. */
export const FORM = "/form";

/** A calendar that this person can use. */
export interface Calendar {
  id: string;
  /** `added`: a person added it. `seen_by` says who sees it. */
  kind: "shared" | "private" | "added";
  name: string;
  colour: Swatch;
  /** How many events are in it. */
  events: number;
  /** Whether this person can add, change and delete events there. */
  can_change: boolean;
  seen_by: "you" | "household" | "people";
  /** The other people who see it, when they are chosen ones and this person can change it. */
  people?: string[];
  /** Only for a deleted one: until when it can come back. */
  restorable_until?: string;
}
/** How many events are in it, in words. */
export const count = ({ events }: Calendar, locale: string) =>
  `${events.toLocaleString(locale)} ${events === 1 ? "event" : "events"}`;
/** The people who see a calendar that its owner shares with chosen ones. */
export const people = ({ people }: Calendar) =>
  people
    ? `You and ${people.length === 1 ? "1 other person" : `${String(people.length)} other people`}`
    : "You and other people";
/** Who sees `what` there. */
export function audience(place: Calendar | undefined, what: string) {
  if (place?.seen_by === "you")
    return `Only you see ${what} in Stube. Whoever runs the server can reach the stored data.`;
  if (place?.seen_by === "people") return `${people(place)} can see ${what}.`;
  // Everyone who sees Household can change it too.
  const change = place?.kind === "added" ? "" : " and change";
  return `Everyone in your household except guests can see${change} ${what}.`;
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
  return items.sort((a, b) => order[a.kind] - order[b.kind]);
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
  const signals = [ctx.signal, late.signal, ...(init?.signal ? [init.signal] : [])];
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
  base + "/" + id.slice("stube:calendar:event:".length);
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
