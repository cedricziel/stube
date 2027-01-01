<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Menu, type MenuItem, type Point } from "@stube/ui";
  import {
    canChange,
    type Calendar,
    type Days,
    type Opened,
    type Outcome,
  } from "./api.ts";
  import Delete from "./Delete.svelte";
  import {
    calendarActions,
    eventActions,
    keyOf,
    type CalendarSteps,
  } from "./item-actions.ts";
  import { dateFormat, type Occurrence } from "./month.ts";
  import Move from "./Move.svelte";
  import { texts } from "./texts/index.ts";

  /**
   * The menus of an event, a day and a calendar, for every view. The owner puts `itemMenu` with
   * `ITEMS` and `ask` around the view, which marks what it draws: `data-event` or `data-title`
   * with `keyOf` for an event, `data-day` for a day, `data-empty` for the free
   * part of one, `data-hours` for one that is as high as its hours, and `data-calendar` with its ID.
   */
  let {
    ctx,
    places,
    events,
    calendar,
    add,
    open,
    read,
    done,
  }: {
    ctx: ModuleContext;
    places: Calendar[];
    /** What is in view, by day. */
    events: Map<string, Occurrence[]> | undefined;
    calendar: CalendarSteps;
    /** Starts a new event on a day, and at a time such as "13:30" if they pointed at one. */
    add: (day: string, start?: string) => void;
    /** Opens an event, or these days of one that repeats. */
    open: (event: Occurrence, days: Days) => void;
    /** Reads an event before a question about it. None when that failed, which the owner says. */
    read: (event: Occurrence, days: Days) => Promise<Opened | undefined>;
    /** A question about an event was answered. */
    done: (
      result: "moved" | "deleted" | "gone" | "changed",
      opened: Opened,
      denied?: ProblemError,
      /** Where the event would have moved to. */
      to?: Calendar,
    ) => Promise<void>;
  } = $props();

  const t = texts();
  const id = $props.id();
  let asked = $state.raw<{ label: string; items: MenuItem[]; at: Point }>();
  /** The question before an event moves to a calendar, or before it is deleted. */
  let question = $state.raw<{ opened: Opened; to?: Calendar }>();
  let busy = $state(false);
  const from = $derived(
    places.find(({ id }) => id === question?.opened.calendar),
  );
  const inFull = $derived(
    dateFormat(ctx.session.locale, { dateStyle: "full" }),
  );

  /** In a month the button of the day covers its events, so what lies under the pointer counts. */
  function eventAt(item: Element, { x, y }: Point): string | undefined {
    const own = item.getAttribute("data-event");
    if (own !== null) return own;
    const root = item.getRootNode() as Document | ShadowRoot;
    return (
      root
        .elementsFromPoint(x, y)
        .find((under) => item.contains(under) && under.matches("[data-title]"))
        ?.getAttribute("data-title") ?? undefined
    );
  }

  const clock = (day: string, start: string) =>
    new Intl.DateTimeFormat(ctx.session.locale, {
      timeStyle: "short",
      timeZone: "UTC",
    }).format(Date.parse(`${day}T${start}:00Z`));

  /** The half hour under the pointer. */
  function timeAt(item: Element, { y }: Point) {
    const { top, height } = item.getBoundingClientRect();
    const half = Math.floor(((y - top) / height) * 48);
    const minutes = Math.min(Math.max(half, 0), 47) * 30;
    return new Date(minutes * 60_000).toISOString().slice(11, 16);
  }

  export function ask(item: Element, at: Point): boolean {
    const key = eventAt(item, at);
    const row = key
      ? [...(events?.values() ?? [])].flat().find((row) => keyOf(row) === key)
      : undefined;
    const hours = item.getAttribute("data-hours");
    const day =
      hours ?? item.getAttribute("data-day") ?? item.getAttribute("data-empty");
    const place = places.find(
      ({ id }) => id === item.getAttribute("data-calendar"),
    );
    if (row) asked = { ...ofEvent(row), at };
    else if (place)
      asked = {
        label: t.menu.of(place.name),
        items: calendarActions(place, calendar),
        at,
      };
    else if (day && places.some(canChange))
      asked = {
        ...ofDay(day, hours ? timeAt(item, at) : undefined),
        at,
      };
    else return false;
    // Focus comes back to what was meant, also when Tab does not reach it.
    const back = item.matches("button")
      ? item
      : item.matches("[data-hours], [data-empty]")
        ? item.closest("[role=region]")
        : day
          ? item.querySelector("button")
          : null;
    if (back instanceof HTMLElement) back.focus({ preventScroll: true });
    return true;
  }

  const ofDay = (day: string, start?: string) => ({
    label: t.menu.of(inFull(day) + (start ? ", " + clock(day, start) : "")),
    items: [
      {
        id: "new",
        label: t.menu.newHere,
        onselect: () => {
          add(day, start);
        },
      },
    ],
  });

  const ofEvent = (row: Occurrence) => ({
    label: t.menu.of(row.title || t.untitled),
    items: row.birthday
      ? [
          {
            id: "open",
            label: t.birthdays.openContact,
            hint: "Enter",
            onselect: () => {
              open(row, "one");
            },
          },
        ]
      : eventActions(row, places, {
          open: (days) => {
            open(row, days);
          },
          move: (to) => void consider(row, "all", to),
          remove: (days) => void consider(row, days),
        }),
  });

  async function consider(row: Occurrence, days: Days, to?: Calendar) {
    const opened = await read(row, days);
    if (opened) question = { opened, ...(to ? { to } : {}) };
  }

  async function answered(result: Outcome, denied?: ProblemError) {
    const { opened, to } = question ?? {};
    question = undefined;
    if (!opened || result === "cancelled") return;
    if (denied?.status === 404) await done("gone", opened);
    else if (denied) await done("gone", opened, denied, to);
    else if (result === "changed") await done("changed", opened);
    else await done(to ? "moved" : "deleted", opened, undefined, to);
  }
</script>

<Menu
  id="{id}-item"
  label={asked?.label ?? ""}
  items={asked?.items ?? []}
  at={asked?.at ?? null}
  ontoggle={(opened: boolean) => {
    if (!opened) asked = undefined;
  }}
/>
{#if question?.to}
  <Move
    {ctx}
    opened={question.opened}
    {from}
    to={question.to}
    bind:busy
    done={answered}
  />
{:else if question}
  <Delete
    {ctx}
    opened={question.opened}
    {from}
    day={inFull(question.opened.day)}
    bind:busy
    done={answered}
  />
{/if}
