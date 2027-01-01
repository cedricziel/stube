import type { MenuItem } from "@stube/ui";
import { canChange, subscribed, type Calendar, type Days } from "./api.ts";
import type { Occurrence } from "./month.ts";
import { texts } from "./texts/index.ts";

/** What a view puts on the element of an event, so that its menu finds the event again. */
export const keyOf = ({ id, recurrence_id }: Occurrence) =>
  `${id} ${recurrence_id ?? ""}`;

/** The events that a block or a "+N" button of the hours stands for. */
export const keysOf = ({ dataset }: HTMLElement) =>
  (dataset["event"] ?? dataset["held"] ?? "").split("\n");

/** What has a menu in a view. */
export const ITEMS =
  "[data-event], [data-day], [data-empty], [data-hours], [data-calendar]";

/** More calendars than this do not fit a menu. The event itself offers them all. */
const NEAR = 4;

export interface EventSteps {
  readonly open: (days: Days) => void;
  readonly move: (to: Calendar) => void;
  readonly remove: (days: Days) => void;
}

/** This person can change an event there. */
const changeable = (row: Occurrence, places: readonly Calendar[]) =>
  places.some((place) => canChange(place) && place.id === row.calendar);

/**
 * Whether this and all following days are something else than all days, for a person who can
 * change them.
 */
export const continues = (row: Occurrence, places: readonly Calendar[]) =>
  row.repeats &&
  !row.too_often &&
  row.recurrence_id !== null &&
  !row.first &&
  changeable(row, places);

/** What a person can do with an event of the calendar, or with one day of it. */
export function eventActions(
  row: Occurrence,
  places: readonly Calendar[],
  { open, move, remove }: EventSteps,
): MenuItem[] {
  const t = texts().menu;
  /** This day can be opened alone, or all days. */
  const both = row.repeats && !row.too_often && row.recurrence_id !== null;
  /** What the event itself is here, when there is no such choice. */
  const whole = row.too_often ? "all" : "one";
  const following = continues(row, places);
  const others = places.filter(
    (place) => canChange(place) && place.id !== row.calendar,
  );
  const changes = changeable(row, places);
  // A day without its series cannot move alone.
  const moves =
    changes &&
    (row.repeats || row.recurrence_id === null) &&
    others.length <= NEAR;
  const item = (
    id: string,
    label: string,
    onselect: () => void,
    more: Partial<MenuItem> = {},
  ): MenuItem => ({ id, label, onselect, ...more });
  return [
    ...(both
      ? [
          item("open", t.openOne, () => {
            open("one");
          }),
          ...(following
            ? [
                item("open-following", t.openFollowing, () => {
                  open("following");
                }),
              ]
            : []),
          item("open-all", t.openAll, () => {
            open("all");
          }),
        ]
      : [
          item(
            "open",
            t.open,
            () => {
              open(whole);
            },
            { hint: "Enter" },
          ),
        ]),
    ...(moves
      ? others.map((to) =>
          item(
            `move ${to.id}`,
            row.repeats ? t.moveAllTo(to.name) : t.moveTo(to.name),
            () => {
              move(to);
            },
          ),
        )
      : []),
    ...(!changes
      ? []
      : both
        ? [
            item(
              "delete",
              t.deleteOne,
              () => {
                remove("one");
              },
              { danger: true },
            ),
            ...(following
              ? [
                  item(
                    "delete-following",
                    t.deleteFollowing,
                    () => {
                      remove("following");
                    },
                    { danger: true },
                  ),
                ]
              : []),
            item(
              "delete-all",
              t.deleteAll,
              () => {
                remove("all");
              },
              { danger: true },
            ),
          ]
        : [
            item(
              "delete",
              t.delete,
              () => {
                remove(whole);
              },
              { danger: true },
            ),
          ]),
  ];
}

export interface CalendarSteps {
  readonly share: (calendar: Calendar) => void;
  readonly hide: (calendar: Calendar) => void;
  readonly leave: (calendar: Calendar) => void;
  readonly takeOver: (calendar: Calendar) => void;
  readonly rename: (calendar: Calendar) => void;
  /** Another colour for this person alone. */
  readonly recolour: (calendar: Calendar) => void;
  /** The events deleted from or replaced in this calendar. */
  readonly recent: (calendar: Calendar) => void;
  readonly save: (calendar: Calendar) => void;
  readonly remove: (calendar: Calendar) => void;
  /** Asks Stube to read a subscribed calendar now. */
  readonly refresh: (calendar: Calendar) => void;
  /** Asks for a new address of a subscribed calendar. */
  readonly address: (calendar: Calendar) => void;
  /** The calendars whose requested reads are followed. */
  readonly watching: readonly string[];
  /** A file is being saved now. */
  readonly saving: boolean;
}

/** What a person can do with a calendar. Only its owner shares, renames and deletes it. */
export function calendarActions(
  calendar: Calendar,
  {
    share,
    hide,
    leave,
    takeOver,
    rename,
    recolour,
    recent,
    save,
    remove,
    refresh,
    address,
    watching,
    saving,
  }: CalendarSteps,
): MenuItem[] {
  const t = texts().menu;
  const file: MenuItem = {
    id: "save",
    label: t.save,
    disabled: saving,
    onselect: () => {
      save(calendar);
    },
  };
  // A server that does not say what is hidden keeps no colour for one person either.
  const colour: MenuItem[] =
    calendar.hidden === undefined
      ? []
      : [
          {
            id: "colour",
            label: t.recolour,
            onselect: () => {
              recolour(calendar);
            },
          },
        ];
  // Only turning the calendar back to the server's colour is offered here; the events change
  // in their contact.
  if (calendar.birthdays) return colour;
  const deleted: MenuItem[] = canChange(calendar)
    ? [
        {
          id: "recent",
          label: texts().recent.title,
          onselect: () => {
            recent(calendar);
          },
        },
      ]
    : [];
  if (calendar.kind !== "added") return [...colour, ...deleted, file];
  if (!calendar.mine)
    return [
      ...colour,
      ...deleted,
      file,
      ...(calendar.can_take_over
        ? [
            {
              id: "take-over",
              label: t.takeOver,
              onselect: () => {
                takeOver(calendar);
              },
            },
          ]
        : []),
      ...(calendar.share !== undefined
        ? [
            {
              id: "leave",
              label: t.leave,
              danger: true,
              onselect: () => {
                leave(calendar);
              },
            },
          ]
        : calendar.seen_by === "household"
          ? [
              {
                id: "hide",
                label: t.hide,
                onselect: () => {
                  hide(calendar);
                },
              },
            ]
          : []),
    ];
  const feed = subscribed(calendar);
  return [
    ...(feed
      ? [
          ...(calendar.subscription?.server && !watching.includes(calendar.id)
            ? [
                {
                  id: "refresh",
                  label: t.refreshNow,
                  onselect: () => {
                    refresh(calendar);
                  },
                },
              ]
            : []),
          {
            id: "address",
            label: t.newAddress,
            onselect: () => {
              address(calendar);
            },
          },
        ]
      : []),
    {
      id: "share",
      label: t.share,
      onselect: () => {
        share(calendar);
      },
    },
    {
      id: "change",
      label: t.rename,
      onselect: () => {
        rename(calendar);
      },
    },
    // An owner has one of their own only from a phone or an assistant.
    ...(calendar.calendar_colour ? colour : []),
    ...deleted,
    file,
    {
      id: "delete",
      label: feed ? t.unsubscribe : t.deleteCalendar,
      danger: true,
      onselect: () => {
        remove(calendar);
      },
    },
  ];
}
