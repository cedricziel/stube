import { ProblemError, type ModuleContext, type Route } from "@stube/sdk";
import { swatches, type RecentlyDeletedOutcome } from "@stube/ui";
import { clientOf, limited, local, refusal, type Schemas } from "./client.ts";
import type { Fields } from "./form.ts";
import type { Occurrence } from "./month.ts";
import { texts } from "./texts/index.ts";

const EVENT = "stube:calendar:event:";
/** The route while the form or an import is open, so that Back has a step to close it. */
export const FORM = "/form";
/** The fixed route of the form that subscribes to a published calendar. */
export const SUBSCRIBE = "/subscribe";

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

/** A calendar that this person can use, and what this page adds to it. */
export type Calendar = Omit<Schemas["CalendarInfo"], "hidden"> & {
  /** Whether this person hides it, on every device. A server from before that does not say. */
  hidden?: boolean;
  /** This person added it, so they can share, rename and delete it. */
  mine?: boolean;
  /** The name of its owner, when that is someone else and the name is known. */
  whose?: string;
  /** The names of `people`, as far as they are known. */
  named?: string[];
  /** The share that names this person, which they can end. */
  share?: string;
};
/** How many events are in it, in words. */
export const count = ({ events }: Calendar, locale: string) =>
  texts().events(events, events.toLocaleString(locale));
/** The people who see a calendar that its owner shares with chosen ones. */
export function people({ people, named = [] }: Calendar) {
  const t = texts().audience;
  if (!people) return t.unknown;
  const shown = named.slice(0, 3);
  return t.people(shown, people.length - shown.length);
}
/** A calendar that follows a published feed. Nobody may change its events. */
export const subscribed = (place: Calendar | undefined) =>
  place?.subscription != null;
/** Whether this person may change events in the calendar. */
export const canChange = (place: Calendar) =>
  place.can_change && !subscribed(place);
/** Someone else added it and is still its owner. */
export const ofOther = ({ owner, mine }: Calendar) => Boolean(owner) && !mine;
/** Somebody added it whose account is gone or who left for good. Nobody shares or renames it. */
export const ownerless = ({ kind, owner }: Calendar) =>
  kind === "added" && !owner;
/** Adds the names of the people in it, by account ID, and the share with this person, by calendar. */
export function withPeople(
  place: Calendar,
  names: ReadonlyMap<string, string>,
  shares: ReadonlyMap<string, string>,
): Calendar {
  const { owner, people } = place;
  const whose = owner && ofOther(place) ? names.get(owner) : undefined;
  const share = place.mine ? undefined : shares.get(place.id);
  return {
    ...place,
    ...(whose === undefined ? {} : { whose }),
    ...(share === undefined ? {} : { share }),
    ...(people ? { named: people.flatMap((id) => names.get(id) ?? []) } : {}),
  };
}
/** Who sees `what` there. */
export function audience(
  place: Calendar | undefined,
  what: "event" | "events",
) {
  const t = texts().audience;
  const more =
    place && ofOther(place) && place.can_change ? t.more(place.whose) : "";
  if (place?.seen_by === "you") return t.you(what);
  if (place?.seen_by === "people") return t.chosen(people(place), what) + more;
  // Everyone who sees Household can change it too.
  return t.household(what, place?.kind !== "added") + more;
}

/** For whom else a change there counts. */
export const alsoFor = (place: Calendar | undefined) =>
  texts().audience.alsoFor[place?.seen_by ?? "household"];

/** The custom properties with the colour of a calendar. Grey for one that is not known. */
export const colours = (place: Calendar | undefined) => {
  const known = swatches.find((name) => name === place?.colour);
  const name = `--swatch-${known ?? "grey"}`;
  return `--edge: var(${name}); --ground: var(${name}-soft)`;
};

/** Their own calendar, which nobody else sees and nobody can share. */
export const isPrivate = (place: Calendar | undefined) =>
  place?.kind === "private" && !place.birthdays;

function nameOf({ kind, name, birthdays }: Schemas["CalendarInfo"]) {
  const t = texts();
  if (birthdays) return t.birthdays.name;
  return kind === "added" ? name : t.names[kind];
}

const order = { private: 0, shared: 1, added: 2 };
const rank = ({ kind, birthdays }: Calendar) => (birthdays ? 3 : order[kind]);
/**
 * Their own calendar comes first: a new event starts there. The birthdays come last. With
 * `deleted`, only those that they can bring back.
 */
export async function calendars(
  ctx: ModuleContext,
  deleted = false,
): Promise<Calendar[]> {
  const query = deleted ? { deleted } : {};
  const { data } = await clientOf(ctx).GET("/api/calendar/v1/calendars", {
    params: { query },
  });
  return data.items
    .map((one) => ({
      ...one,
      name: nameOf(one),
      mine: Boolean(one.owner) && one.owner === ctx.session.accountId,
    }))
    .sort((a, b) => rank(a) - rank(b));
}

/** After a refusal: the first of these that this person cannot change now, if Calendar still answers. */
export async function lost(
  ctx: ModuleContext,
  ...tried: (Calendar | undefined)[]
) {
  try {
    const now = await calendars(ctx);
    return tried.find(
      (one) => one && !now.find(({ id }) => id === one.id)?.can_change,
    );
  } catch {
    return undefined;
  }
}

export async function request(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
  wait?: number,
) {
  const response = await limited(ctx, path, init, wait);
  if (!response.ok) throw await refusal(response);
  return response;
}

/**
 * The sign-in of this page ended. When another tab has signed in since, the server refuses
 * changes from here by their token.
 */
export const signedOut = (error: unknown) =>
  error instanceof ProblemError &&
  (error.status === 401 || error.type === "urn:stube:problem:web:csrf-failed");

/** Which days of an event are meant: this one, this and all following ones, or all. */
export type Days = "one" | "following" | "all";

/** An event, or one day of it, as the form opens it. */
export interface Opened {
  id: string;
  calendar: string;
  /** The day alone, or the first of the following ones. None for the whole event. */
  recurrence: string | null;
  /** That day and all following ones. */
  following: boolean;
  repeats: boolean;
  /** The day that the person chose it on, for the words of the form. */
  day: string;
  title: string;
  etag: string;
  /** None when these fields cannot say what the event is. */
  event: Fields | null;
  has_reminder: boolean;
  /** How many days of it were changed one by one. */
  changed: number;
}

type Asked = Pick<
  Opened,
  "id" | "calendar" | "recurrence" | "following" | "repeats" | "day" | "title"
>;

/** The days in a request about an event. */
export const daysOf = ({ recurrence, following }: Asked) => ({
  ...(recurrence === null ? {} : { recurrence_id: recurrence }),
  ...(following ? { and_following: true } : {}),
});

/**
 * How many days were changed one by one: of all, or from a day on. They name their first date by
 * the clocks of the series, as its start does.
 */
function changedDays(ical: string, from = "") {
  const dates = ical.matchAll(/^RECURRENCE-ID(?:;[^:\r\n]*)?:(\d{8})/gim);
  return [...dates].filter(([, date = ""]) => date >= from).length;
}

export async function read(ctx: ModuleContext, asked: Asked): Promise<Opened> {
  const { recurrence } = asked;
  const { data } = await clientOf(ctx).GET("/api/calendar/v1/events/{id}", {
    params: {
      path: { id: local(asked.id) },
      query: daysOf(asked),
    },
  });
  const { etag, event, has_reminder, ical } = data;
  const whole = asked.repeats && (recurrence === null || asked.following);
  const from = asked.following
    ? (event?.start.date ?? event?.start.date_time ?? "").slice(0, 10)
    : "";
  const { title } = asked;
  return {
    ...asked,
    ...{ etag, event, has_reminder },
    changed: whole ? changedDays(ical, from.replaceAll("-", "")) : 0,
    title: event?.title === "" ? title : (event?.title ?? title),
  };
}

/** How a question before a move or a deletion ends. */
export type Outcome = "cancelled" | "done" | "changed" | "denied";

/** How the list of one calendar's deleted events ended. */
export type RecentOutcome = RecentlyDeletedOutcome;

/** What to open for a row of the day list. */
export const asked = (row: Occurrence, days: Days): Asked => ({
  id: row.id,
  calendar: row.calendar,
  // A day without its series is still a day of its own.
  recurrence: days === "all" ? null : row.recurrence_id,
  following: days === "following",
  repeats: row.repeats,
  day: row.start.slice(0, 10),
  title: row.title || texts().untitled,
});
