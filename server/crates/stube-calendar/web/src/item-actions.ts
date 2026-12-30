import type { MenuItem } from "@stube/ui";
import type { Calendar, Days } from "./api.ts";
import type { Occurrence } from "./month.ts";

/** What a view puts on the element of an event, so that its menu finds the event again. */
export const keyOf = ({ id, recurrence_id }: Occurrence) =>
  `${id} ${recurrence_id ?? ""}`;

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
  places.some(({ id, can_change }) => can_change && id === row.calendar);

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
  /** This day can be opened alone, or all days. */
  const both = row.repeats && !row.too_often && row.recurrence_id !== null;
  /** What the event itself is here, when there is no such choice. */
  const whole = row.too_often ? "all" : "one";
  const following = continues(row, places);
  const others = places.filter(
    ({ id, can_change }) => can_change && id !== row.calendar,
  );
  const changes = changeable(row, places);
  // A day without its series cannot move alone.
  const moves =
    changes &&
    (row.repeats || row.recurrence_id === null) && others.length <= NEAR;
  const item = (
    id: string,
    label: string,
    onselect: () => void,
    more: Partial<MenuItem> = {},
  ): MenuItem => ({ id, label, onselect, ...more });
  return [
    ...(both
      ? [
          item("open", "Open this day", () => {
            open("one");
          }),
          ...(following
            ? [
                item("open-following", "Open this and all following days", () => {
                  open("following");
                }),
              ]
            : []),
          item("open-all", "Open all days", () => {
            open("all");
          }),
        ]
      : [
          item(
            "open",
            "Open",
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
            row.repeats ? `Move all days to ${to.name}` : `Move to ${to.name}`,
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
            "Delete this day",
            () => {
              remove("one");
            },
            { danger: true },
          ),
          ...(following
            ? [
                item(
                  "delete-following",
                  "Delete this and all following days",
                  () => {
                    remove("following");
                  },
                  { danger: true },
                ),
              ]
            : []),
          item(
            "delete-all",
            "Delete all days",
            () => {
              remove("all");
            },
            { danger: true },
          ),
        ]
      : [
          item(
            "delete",
            "Delete event",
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
  readonly save: (calendar: Calendar) => void;
  readonly remove: (calendar: Calendar) => void;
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
    save,
    remove,
    saving,
  }: CalendarSteps,
): MenuItem[] {
  const file: MenuItem = {
    id: "save",
    label: "Save as a file",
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
            label: "Change colour for you",
            onselect: () => {
              recolour(calendar);
            },
          },
        ];
  // It has no events to save, and each changes in its contact.
  if (calendar.birthdays) return colour;
  if (calendar.kind !== "added") return [...colour, file];
  if (!calendar.mine)
    return [
      ...colour,
      file,
      ...(calendar.can_take_over
        ? [
            {
              id: "take-over",
              label: "Take over calendar",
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
              label: "Leave calendar",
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
              label: "Hide (you cannot leave a household calendar)",
              onselect: () => {
                hide(calendar);
              },
            },
          ]
        : []),
    ];
  return [
    {
      id: "share",
      label: "Share calendar",
      onselect: () => {
        share(calendar);
      },
    },
    {
      id: "change",
      label: "Rename or change colour",
      onselect: () => {
        rename(calendar);
      },
    },
    // An owner has one of their own only from a phone or an assistant.
    ...(calendar.calendar_colour ? colour : []),
    file,
    {
      id: "delete",
      label: "Delete calendar",
      danger: true,
      onselect: () => {
        remove(calendar);
      },
    },
  ];
}
