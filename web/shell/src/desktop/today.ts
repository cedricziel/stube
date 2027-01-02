/** What is on today for this person: appointments that are not over, and tasks that are due. */
import type { ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import type { IconName } from "@stube/tokens/icons";
import { texts } from "../texts/index.ts";
import { stillIn } from "./household.ts";

type Schemas = components["schemas"];
type Api = Pick<ModuleContext["api"], "fetch">;

export type Kind = "calendar" | "tasks";

export interface Entry {
  readonly id: string;
  readonly icon: IconName;
  readonly name: string;
  readonly about: string;
  /** Says that it is overdue. */
  readonly late?: string;
  /** Where it opens, such as `/calendar/event/<id>`. */
  readonly link: string;
}

/** How many there are, for the line under the date. */
export interface Counts {
  readonly calendar: number;
  readonly tasks: number;
  /** All the tasks are overdue, none is for today only. */
  readonly late: boolean;
}

/** All there can be on one page. */
const PAGE = 200;

const uuid = (id: string): string => id.slice(id.lastIndexOf(":") + 1);

/** A day by the clock of this device, as `2026-12-31`. Swedish writes it so. */
export const dayOf = (at: Date): string =>
  new Intl.DateTimeFormat("sv-SE").format(at);

async function appointments(
  client: ApiClient<paths>,
  now: Date,
  locale: string,
  signal: AbortSignal,
): Promise<Entry[]> {
  const t = texts().home.today;
  const today = dayOf(now);
  const tomorrow = new Date(now);
  tomorrow.setDate(now.getDate() + 1);
  const day = {
    from: today,
    to: dayOf(tomorrow),
    time_zone: new Intl.DateTimeFormat().resolvedOptions().timeZone,
    shown: true,
    limit: PAGE,
  };
  const found: Schemas["CalendarOccurrence"][] = [];
  let cursor: string | null = null;
  do {
    const { data }: { data: Schemas["CalendarOccurrences"] } = await client.GET(
      "/api/calendar/v1/occurrences",
      {
        params: { query: { ...day, ...(cursor ? { cursor } : {}) } },
        signal,
      },
    );
    // Nobody can rely on a day with holes.
    if (data.incomplete) return [];
    found.push(...data.items);
    cursor = data.next_cursor;
  } while (cursor);
  const clock = new Intl.DateTimeFormat(locale, { timeStyle: "short" });
  const when = (event: Schemas["CalendarOccurrence"]): string => {
    if (event.birthday) return t.birthday;
    const from = dayOf(new Date(event.start));
    const to = dayOf(new Date(event.end));
    if (event.all_day || (from < today && to > today)) return t.allDay;
    return from < today
      ? t.until(clock.format(new Date(event.end)))
      : clock.format(new Date(event.start));
  };
  return found
    .filter(
      (event) =>
        event.cancelled !== true &&
        // Only its first day is named, which can be long ago.
        !event.too_often &&
        (event.all_day || Date.parse(event.end) > now.getTime()),
    )
    .sort((a, b) => Number(b.all_day) - Number(a.all_day))
    .map((event) => ({
      id: `${event.id} ${event.recurrence_id ?? event.start}`,
      icon: event.birthday ? ("birthday" as const) : ("calendar" as const),
      name: event.title || t.untitled,
      about: [when(event), event.place].filter(Boolean).join(" · "),
      link: event.birthday
        ? `/contacts/contact/${event.id}`
        : `/calendar/event/${uuid(event.id)}?day=${today}`,
    }));
}

/** Mine, and after them those that nobody was given, which nobody else would be told about. */
async function dueTasks(
  client: ApiClient<paths>,
  account: string,
  now: Date,
  locale: string,
  signal: AbortSignal,
): Promise<Entry[]> {
  const t = texts().home.today;
  const today = dayOf(now);
  const found: Schemas["DueChore"][] = [];
  let cursor: string | null = null;
  // A task that is missing here without a word would be missed.
  do {
    const { data }: { data: Schemas["DueChorePage"] } = await client.GET(
      "/api/tasks/v1/chores/due",
      {
        params: {
          query: { by: today, limit: PAGE, ...(cursor ? { cursor } : {}) },
        },
        signal,
      },
    );
    found.push(...data.items);
    cursor = data.next_cursor;
  } while (cursor);
  const others = (task: Schemas["DueChore"]) => Number(!task.assignee);
  const date = new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    timeZone: "UTC",
  });
  return found
    .filter(({ assignee }) => !assignee || assignee === account)
    .sort((a, b) => others(a) - others(b))
    .map((task) => ({
      id: task.id,
      icon: "list" as const,
      name: task.title,
      about: [
        task.due_on < today ? date.format(new Date(task.due_on)) : t.due,
        ...(task.assignee ? [] : [t.nobody]),
      ].join(" · "),
      ...(task.due_on < today ? { late: `${t.overdue} ·` } : {}),
      link: `/tasks/lists/stube:tasks:list:${task.list_id}?task=${task.id}`,
    }));
}

/** Reads one of the two. None when the session is for another household by now. */
export async function readToday(
  kind: Kind,
  api: Api,
  {
    account,
    household,
    locale,
    now,
  }: { account: string; household: string; locale: string; now: Date },
  signal: AbortSignal,
): Promise<Entry[]> {
  const client = createApiClient<paths>(api);
  const found =
    kind === "calendar"
      ? await appointments(client, now, locale, signal)
      : await dueTasks(client, account, now, locale, signal);
  return found.length && (await stillIn(client, household, signal))
    ? found
    : [];
}

/** Some entries of one kind, and how many more there are. */
export interface Group {
  readonly kind: Kind;
  readonly shown: readonly Entry[];
  readonly rest: number;
}

const ROWS = 5;
const KEPT_FOR_TASKS = 2;

/**
 * Five at most, two of them for tasks. What is there already stays as it is, and what comes
 * later gets the rows that are left. `waits` keeps the two for tasks that have not answered.
 */
export function arrange(
  before: readonly Group[],
  come: readonly (readonly [Kind, readonly Entry[]])[],
  waits = false,
): Group[] {
  const groups = [...before];
  let free = ROWS - groups.reduce((sum, { shown }) => sum + shown.length, 0);
  const waiting = come
    .filter(([, entries]) => entries.length)
    .sort(([a], [b]) => a.localeCompare(b));
  const tasks = waits
    ? KEPT_FOR_TASKS
    : (waiting.find(([kind]) => kind === "tasks")?.[1].length ?? 0);
  for (const [kind, entries] of waiting) {
    const kept = kind === "calendar" ? Math.min(KEPT_FOR_TASKS, tasks) : 0;
    const shown = entries.slice(0, Math.max(0, free - kept));
    free -= shown.length;
    groups.push({ kind, shown, rest: entries.length - shown.length });
  }
  return groups;
}
