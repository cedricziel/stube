import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, render, waitFor } from "@testing-library/svelte";
import type { Swatch } from "@stube/ui";
import type { Calendar } from "../src/api.ts";
import type { Occurrence } from "../src/month.ts";
import Root from "../src/Root.svelte";

export const id = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
export const calendar = "stube:calendar:calendar:" + id;
export const own =
  "stube:calendar:calendar:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b11";
export const club = "stube:calendar:added:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b12";
export const place = (
  id: string,
  kind: Calendar["kind"],
  name: string,
  colour: Swatch,
  more: Partial<Calendar> = {},
): Calendar => ({
  id,
  kind,
  name,
  colour,
  events: 0,
  can_change: true,
  hidden: false,
  seen_by: kind === "shared" ? "household" : "you",
  ...more,
});
export const events = "/api/calendar/v1/events";
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;

/** A time in the browser's zone, with its offset, as the server answers it. */
export function local(text: string) {
  const at = new Date(text);
  const minutes = -at.getTimezoneOffset();
  const pad = (n: number) => String(Math.floor(n)).padStart(2, "0");
  const wall = new Date(at.getTime() + minutes * 60_000).toISOString();
  const ahead = Math.abs(minutes);
  return `${wall.slice(0, 19)}${minutes < 0 ? "-" : "+"}${pad(ahead / 60)}:${pad(ahead % 60)}`;
}

export function occurrence(
  title: string,
  start: string,
  end: string,
  more: Partial<Occurrence> = {},
): Occurrence {
  const all_day = start.length === 10;
  return {
    id: "stube:calendar:event:" + id,
    calendar,
    etag: '"tag"',
    title,
    place: null,
    start: all_day ? start : local(start),
    end: all_day ? end : local(end),
    all_day,
    repeats: false,
    first: false,
    changed: false,
    recurrence_id: null,
    too_often: false,
    ...more,
  };
}

/** Chooses New event, which waits until the calendars are known. */
export async function newEvent(view: ReturnType<Fake["open"]>) {
  const button = await waitFor(() => {
    const found = view.getByRole("button", { name: "New event" });
    if ((found as HTMLButtonElement).disabled) throw new Error("Still loading");
    return found;
  });
  await fireEvent.click(button);
  return view.findByRole("form", { name: "New event" });
}

/** Chooses Import or Refresh, which are in the menu when the window is narrow. */
export async function action(
  view: ReturnType<Fake["open"]>,
  name: "Import" | "Refresh",
) {
  const button = await waitFor(() => {
    const found =
      view.queryByRole("button", { name }) ??
      view.queryByRole("menuitem", { name, hidden: true });
    if (
      !found ||
      (found as HTMLButtonElement).disabled ||
      found.ariaDisabled === "true"
    )
      throw new Error("Still loading");
    return found;
  });
  await fireEvent.click(button);
}

/** The calendars behind a page. */
export class Fake {
  days: Occurrence[] = [];
  incomplete = false;
  calendars: Calendar[] = [
    place(calendar, "shared", "Household", "blue"),
    place(own, "private", "Private", "teal"),
  ];
  /** Those that this person can bring back. */
  deleted: Calendar[] = [];
  /** A status for every request, once set. */
  denied = 0;
  pageSize = 200;
  /** Holds every answer back until it is settled. */
  hold: Promise<void> | undefined;
  /** The same, for reads only. */
  holdReads: Promise<void> | undefined;
  readonly asked: URLSearchParams[] = [];
  readonly sent: { path: string; init: RequestInit }[] = [];
  /** Who is in the household, with their names. */
  members: { id: string; display_name: string; role: string }[] = [];
  /** The answer to a choice what to hide. 0 loses it. */
  display = 200;
  /** A server from before that was kept. */
  older = false;
  /** Answers the core about shares. */
  core: (path: string, init?: RequestInit) => Response | undefined = () =>
    undefined;
  /** Answers `GET /calendars` itself, to show what changes between reads. */
  calendarList: (path: string, init?: RequestInit) => Response | undefined =
    () => undefined;
  /** Answers an event itself, and every change. `undefined` answers 404. */
  event: (path: string, init?: RequestInit) => Response | undefined = () =>
    undefined;

  static problem(status: number, title: string) {
    return Response.json(
      { title },
      { status, headers: { "Content-Type": "application/problem+json" } },
    );
  }

  private answer(path: string, init?: RequestInit) {
    if (init?.method) this.sent.push({ path, init });
    if (this.denied) return Fake.problem(this.denied, "Access revoked");
    const url = new URL(path, "https://stube.example");
    if (url.pathname === "/api/calendar/v1/calendars" && !init?.method) {
      const custom = this.calendarList(path, init);
      if (custom) return custom;
      return Response.json({
        items: (url.searchParams.has("deleted")
          ? this.deleted
          : this.calendars
        ).map(({ hidden, ...one }) => ({
          ...(one.kind === "added" ? { owner: this.accountId } : {}),
          ...one,
          ...(this.older ? {} : { hidden }),
        })),
      });
    }
    const chosen = /\/calendars\/([^/]+)\/display$/.exec(url.pathname)?.[1];
    if (chosen && !this.older) {
      if (!this.display) throw new TypeError("Failed to fetch");
      if (this.display !== 200) return Fake.problem(this.display, "Refused");
      const { colour, ...choice } = JSON.parse(init?.body as string) as {
        hidden?: boolean;
        colour?: Swatch | null;
      };
      this.calendars = this.calendars.map((one) => {
        if (!one.id.endsWith(chosen)) return one;
        const { calendar_colour, ...rest } = { ...one, ...choice };
        const theirs = calendar_colour ?? one.colour;
        if (colour === undefined) return { ...one, ...choice };
        return colour === null
          ? { ...rest, colour: theirs }
          : { ...rest, colour, calendar_colour: theirs };
      });
      return Response.json(
        this.calendars.find(({ id }) => id.endsWith(chosen)),
      );
    }
    if (url.pathname === "/api/v1/household/members")
      return Response.json({ items: this.members, next_cursor: null });
    if (url.pathname.startsWith("/api/v1/"))
      return this.core(path, init) ?? Fake.problem(404, "Not found");
    if (url.pathname !== "/api/calendar/v1/occurrences")
      return this.event(path, init) ?? Fake.problem(404, "Not found");
    this.asked.push(url.searchParams);
    const from = url.searchParams.get("from") ?? "";
    const to = url.searchParams.get("to") ?? "";
    const found = this.days
      .filter((day) => day.start.slice(0, 10) < to && day.end >= from)
      .filter(
        ({ calendar }) =>
          this.older ||
          !url.searchParams.has("shown") ||
          !this.calendars.find(({ id }) => id === calendar)?.hidden,
      )
      .sort((a, b) => a.start.localeCompare(b.start));
    const first = Number(url.searchParams.get("cursor") ?? 0);
    const next = first + this.pageSize;
    return Response.json({
      items: found.slice(first, next),
      next_cursor: next < found.length ? String(next) : null,
      incomplete: this.incomplete,
    });
  }

  /** The browser keeps the last view for each person. No other test is this one. */
  readonly accountId = `stube:core:account:${crypto.randomUUID()}`;
  /** The view that they used before in this browser. */
  last: string | undefined = "month";
  /** What the page asks of its host, once opened. */
  ctx = createTestContext();

  /** The bodies of all changes, in order. */
  get bodies() {
    return this.sent.map(
      ({ init }) => JSON.parse(init.body as string) as Record<string, unknown>,
    );
  }

  /** The host of a page, for `open` or the module's own `mount`. */
  host(locale: string, route = "/") {
    const base = createTestContext({
      session: { locale, timeZone: zone, accountId: this.accountId },
      route,
    });
    this.ctx = Object.defineProperties(
      {},
      {
        // `route` is a getter: a spread would copy its first value.
        ...Object.getOwnPropertyDescriptors(base),
        api: {
          value: {
            ...base.api,
            // A lost connection throws, like the real one.
            fetch: async (path: string, given: RequestInit = {}) => {
              await Promise.resolve();
              const { method, ...read } = given;
              // Some reads name their method and some do not.
              const init: RequestInit = method === "GET" ? read : given;
              const held =
                this.hold ?? (init.method ? undefined : this.holdReads);
              if (held)
                await new Promise<void>((resolve, reject) => {
                  void held.then(resolve);
                  init.signal?.addEventListener("abort", () => {
                    reject(new DOMException("Aborted", "AbortError"));
                  });
                });
              return this.answer(path, init);
            },
          },
        },
      },
    ) as typeof base;
    const { householdId } = this.ctx.session;
    const key = `stube.calendar.view.${householdId}.${this.accountId}`;
    if (this.last && !localStorage.getItem(key))
      localStorage.setItem(key, this.last);
    return this.ctx;
  }

  open(locale = "en-GB", route = "/") {
    return render(Root, { ctx: this.host(locale, route) });
  }
}
