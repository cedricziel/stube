import type { AccessGained, AccessKept, Swatch } from "@stube/ui";
import type { Calendar } from "../api.ts";

type SeenBy = Calendar["seen_by"];
/** One event, or several from a file. */
type What = "event" | "events";
const these = { event: "this event", events: "these events" };

const events = (count: number, shown = String(count)) =>
  `${shown} ${count === 1 ? "event" : "events"}`;

/** Where an event goes away, by who sees its calendar. */
const where: Record<SeenBy, string> = {
  you: "here and on your phone",
  people: "for everyone who sees this calendar and on their phones",
  household: "for everyone in the household and on their phones",
};
const refreshed = "Copies on their phones go away at the next refresh.";

/** The question before someone gets a calendar. Without a number it says "all". */
function gains(
  { who, household, guest, role, raised }: AccessGained,
  name: string,
  events: number | undefined,
  /** That number as the person's region writes it. */
  shown: string,
): string {
  const change = role === "editor";
  const can = raised
    ? "will be able to change"
    : change
      ? "will see and can change"
      : "will see";
  const subject = household ? "Everyone in your household except guests" : who;
  const now = guest
    ? `${who} is a guest and can’t see “${name}” now. As a member, `
    : "";
  if (events === 0)
    return `${now || `“${name}” has no events yet. `}${subject} ${can} what is added.${household ? " That includes people who join later." : ""}`;
  const all =
    events === undefined
      ? "all events"
      : events === 1
        ? "the 1 event"
        : `all ${shown} events`;
  const secret =
    events === 1 ? "also if it is marked private" : "also those marked private";
  return `${now}${subject} ${can} ${all} in “${name}”, ${secret}${household ? ", and people who join later too" : ""}.`;
}

/** The question before a share ends. */
function loses(who: string, kept: AccessKept): string {
  if (kept.throughEveryone)
    return `Stop sharing with ${who}? They can still see the calendar through “Everyone in the household”.${kept.losesAdding ? " They can no longer change it." : ""}`;
  if (kept.household)
    return `Stop sharing with everyone in the household? ${kept.named ? "People you chose by name keep the calendar. The others" : "They"} no longer see it. ${refreshed}`;
  return `Stop sharing with ${who}? They no longer see the calendar. ${refreshed}`;
}

/** Calendar in English. */
export const en = {
  calendar: "Calendar",
  calendars: "Calendars",
  untitled: "Untitled",
  close: "Close",
  cancel: "Cancel",
  tryAgain: "Try again",
  refresh: "Refresh",
  /** With the number as the person's region writes it. */
  events,
  birthdays: {
    /** The calendar with the birthdays from Contacts. */
    name: "Birthdays",
    openContact: "Open contact",
    /** What a birthday says in place of a time. */
    when: (age: number | null | undefined) =>
      age == null ? "Birthday" : `Birthday, turns ${String(age)}`,
  },
  views: {
    legend: "View",
    day: "Day",
    work: "Work week",
    week: "Week",
    month: "Month",
  },
  steps: {
    today: "Today",
    previous: {
      day: "Previous day",
      week: "Previous week",
      month: "Previous month",
    },
    next: { day: "Next day", week: "Next week", month: "Next month" },
  },
  page: {
    newEvent: "New event",
    chooseCalendars: (hidden: number) =>
      `Calendars${hidden ? `, ${String(hidden)} hidden` : ""}`,
    more: "More actions",
    import: "Import",
    connect: "Connect a phone",
    connectElsewhere:
      "Open Settings on the web and choose App passwords and tokens.",
    saveAsFile: (name: string) => `Save ${name} as a file`,
    deletedCalendars: "Deleted calendars",
    localTime: (zone: string) => `Local time · ${zone}`,
    incomplete: (several: boolean) =>
      `Some events are missing here. They need too much work or cannot be read.${
        several ? " Hiding a calendar can help." : ""
      } Nothing in the calendar was changed.`,
    loading: "Loading calendar",
    opening: "Opening event",
    loadFailed: "Could not load calendar",
  },
  /** One day in words. */
  day: {
    today: "today",
    none: "no events",
    maybeMissing: "events may be missing",
    atLeast: (known: string) => `at least ${known}`,
    empty: "No events on this day",
    emptyShown: "No events in the calendars you show",
    emptyMaybe: "Events of this day may be missing",
    changed: "Changed",
    repeats: "Repeats",
  },
  /** When an event is. */
  time: {
    tooOften: "Repeats too often to show",
    allDay: "All day",
    allDays: (from: string, to: string) => `All day · ${from} – ${to}`,
  },
  hours: {
    label: "Hours",
    before: "continues from the day before",
    after: "continues on the next day",
    changed: "changed",
    repeats: "repeats",
    more: (count: number, day: string) => `${String(count)} more on ${day}`,
  },
  /** The question which days of an event to open. */
  which: {
    description: "This event repeats. What do you want to open?",
    one: "Only this day",
    following: "This and all following days",
    all: "All days",
  },
  /** The menu of an event, a day or a calendar. */
  menu: {
    of: (name: string) => `Actions for ${name}`,
    newHere: "New event here",
    open: "Open",
    openOne: "Open this day",
    openFollowing: "Open this and all following days",
    openAll: "Open all days",
    moveTo: (name: string) => `Move to ${name}`,
    moveAllTo: (name: string) => `Move all days to ${name}`,
    delete: "Delete event",
    deleteOne: "Delete this day",
    deleteFollowing: "Delete this and all following days",
    deleteAll: "Delete all days",
    save: "Save as a file",
    recolour: "Change colour for you",
    takeOver: "Take over calendar",
    leave: "Leave calendar",
    hide: "Hide (you cannot leave a household calendar)",
    share: "Share calendar",
    rename: "Rename or change colour",
    deleteCalendar: "Delete calendar",
  },
  /** The list of calendars. */
  list: {
    label: "Calendars to show",
    you: "Only you",
    household: "Shared with the household",
    people: "Shared with chosen people",
    contacts: "From Contacts",
    from: (name: string) => `from ${name}`,
    withYou: "shared with you",
    ownerLeft: "its owner has left",
    more: (name: string) => `More for ${name}`,
    add: "New calendar",
  },
  /** What was done. */
  done: {
    saved: "Event saved",
    moved: "Event moved",
    deleted: "Event deleted",
    calendarAdded: "Calendar added",
    calendarChanged: "Calendar changed",
    calendarDeleted: "Calendar deleted",
    calendarLeft: "You left the calendar",
    calendarTaken: "The calendar is yours now",
    calendarRestored: "Calendar restored",
  },
  /** Why something is not as they expect. */
  notices: {
    linkedDayGone: "This event is not on that day any more.",
    linkedGone: "This event is not in the calendar any more.",
    eventGone: (title: string) => `“${title}” is not in the calendar any more.`,
    dayGone: (title: string) => `“${title}” is not on that day any more.`,
    changedMeanwhile: (title: string) =>
      `“${title}” was changed meanwhile. Look at it and try again.`,
    openFailed: (title: string) =>
      `Could not open “${title}”. Refresh and try again.`,
    contactFailed: (title: string) =>
      `Could not open the contact “${title}”. Try again.`,
    calendarGone: (name: string) => `“${name}” is not there any more.`,
    cannotTakeOver: (name: string) => `You cannot take over “${name}” now.`,
    hideFailed: (name: string) => `Could not hide “${name}”. Try again.`,
    showFailed: (name: string) => `Could not show “${name}”. Try again.`,
    cannotChange: (name: string) =>
      `You cannot change events in ${name} any more, so nothing was done.`,
  },
  /** Who sees a calendar. */
  audience: {
    /** People whose calendar is not theirs do not learn who else sees it. */
    unknown: "You and other people",
    /** This person, those with a known name, and so many others. */
    people: (names: string[], others: number) => {
      const rest = `${String(others)} other ${others === 1 ? "person" : "people"}`;
      const all = ["You", ...names, ...(others ? [rest] : [])];
      return `${all.slice(0, -1).join(", ")} and ${all.at(-1) ?? ""}`;
    },
    you: (what: What) =>
      `Only you see ${these[what]} in Stube. Whoever runs the server can reach the stored data.`,
    chosen: (who: string, what: What) => `${who} can see ${these[what]}.`,
    household: (what: What, change: boolean) =>
      `Everyone in your household except guests can see${change ? " and change" : ""} ${these[what]}.`,
    /** Added when its owner is someone else. */
    more: (owner: string | undefined) =>
      ` ${owner ?? "Its owner"} can share this calendar with more people.`,
    /** Ends a sentence about a change. */
    alsoFor: {
      you: "",
      people: ", for everyone who sees this calendar",
      household: ", for everyone in the household",
    },
  },
  /** Nobody knows whether a request was done. */
  unanswered: {
    deleted:
      "The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once.",
    moved:
      "The server did not answer, so it is not known whether it was moved. Try again: it is moved only once.",
    left: "The server did not answer, so it is not known whether you left. Try again: you leave only once.",
    taken:
      "The server did not answer, so it is not known whether the calendar is yours. Try again: you take it over only once.",
    restored:
      "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
  },
  /** The question before an event, or days of it, are deleted. */
  deleteEvent: {
    title: (name: string) => `Delete “${name}”?`,
    titleOn: (name: string, day: string) => `Delete “${name}” on ${day}?`,
    titleFrom: (name: string, day: string) =>
      `Delete “${name}” from ${day} on?`,
    all: (repeats: boolean, from: SeenBy) =>
      `This deletes the event${repeats ? " with all its days," : ""} ${where[from]}.`,
    one: (from: SeenBy) =>
      `The other days stay. This deletes the day ${where[from]}.`,
    following: (from: SeenBy) =>
      `The days before it stay. This deletes that day and all following days ${where[from]}. It cannot be undone.`,
  },
  /** The question before an event goes to another calendar. */
  move: {
    title: (name: string, to: string) => `Move “${name}” to ${to}?`,
    allDays: "This moves all its days. ",
    household: (change: boolean) =>
      `Everyone in your household except guests will see ${change ? "and can change " : ""}this.`,
    people: (who: string) => `${who} will see this.`,
    others: `The others will no longer see it. ${refreshed}`,
    you: "Only you see it there, as now.",
    /** What the people lose who have it now. */
    lose: (from: string) =>
      ` People who see it only in ${from} no longer see it. ${refreshed}`,
    loseChange: (from: string) =>
      ` People who can change it in ${from} may only see it there.`,
    reminder: " Its reminder will ring for them too.",
    conflict: (to: string) =>
      `${to} already has this event, or an earlier try still runs. Look there before you try again.`,
  },
  deleteCalendar: {
    title: (name: string) => `Delete “${name}”?`,
    description: (events: string | undefined, shared: boolean) =>
      [
        events
          ? `This deletes the calendar with its ${events}.`
          : "This deletes the calendar. It has no events.",
        ...(shared ? ["The others no longer see it."] : []),
        "You can restore it for 30 days under More actions, Deleted calendars.",
        ...(shared ? ["Then only you see it."] : []),
      ].join(" "),
  },
  leave: {
    title: (name: string) => `Leave “${name}”?`,
    household: (name: string, change: boolean) =>
      `This ends only the share with your name. You still see “${name}”, because the whole household has it${change ? ", but you may no longer be able to change it" : ""}.`,
    people: (name: string) => `You no longer see “${name}” and its events.`,
    again: (owner: string | undefined) =>
      ` Only ${owner ?? "its owner"} can share it with you again.`,
    noOwner: " It has no owner now who could share it with you again.",
  },
  takeOver: {
    title: (name: string) => `Take over “${name}”?`,
    description: (canChange: boolean) =>
      `Its owner has left. You become its owner, so you can ${
        canChange ? "" : "change its events, and "
      }share, rename and delete it. Nobody else gets or loses access.`,
    conflict: "This calendar has an owner now.",
    full: "You have 20 calendars, which is the most that one person can have. A deleted one counts until it is gone for good.",
  },
  /** The calendars that can be restored. */
  deleted: {
    title: "Deleted calendars",
    description:
      "You can restore a calendar for 30 days, with all its events. Only you see it then.",
    until: (day: string) => `, until ${day}`,
    restore: "Restore",
    restoreOne: (name: string) => `Restore ${name}`,
    none: "You have no deleted calendars.",
    loading: "Loading deleted calendars",
    loadFailed: "Could not load the deleted calendars.",
    tooLate: (name: string) => `“${name}” cannot be restored any more.`,
    signedOut: "You are signed out. Reload the page and sign in again.",
  },
  /** A calendar gets a name or a colour. */
  naming: {
    new: "New calendar",
    change: (name: string) => `Change “${name}”`,
    yours: (name: string) => `Your colour for “${name}”`,
    aboutNew:
      "Only you see this calendar and what is in it. You can share it afterwards.",
    aboutChange: "Its events stay as they are.",
    aboutYours:
      "Only you see it in this colour, on all your devices. Nobody else sees a change.",
    name: "Name",
    colour: "Colour",
    colours: {
      teal: "Teal",
      blue: "Blue",
      purple: "Purple",
      pink: "Pink",
      red: "Red",
      orange: "Orange",
      green: "Green",
      grey: "Grey",
    } satisfies Record<Swatch, string>,
    own: (colour: string) => `Calendar’s own (${colour})`,
    save: "Save",
    add: "Add calendar",
    tooOld:
      "This save is too old to repeat, and may have worked. Look at your calendars before you save again.",
    signedOut:
      "You are signed out, so nothing can be saved here. Reload the page and sign in again.",
    changeUnknown:
      "Could not confirm the save. The change may already be made. Try again: it is made only once.",
    addUnknown:
      "Could not confirm the save. The calendar may already be there. Try again: it is added only once.",
  },
  /** Saving a calendar as a file. */
  file: {
    saved: (name: string) => `${name} saved.`,
    failed: (name: string) => `${name} could not be saved. Try again.`,
    oldHub:
      "This version of Hub cannot save a calendar. Update Hub, or open Stube in a browser.",
    /** The household's calendar and their own are called what every household calls them. */
    named: (name: string) => `${name} calendar`,
  },
  sharing: {
    title: (name: string) => `Share “${name}”`,
    description:
      "“Can see” is for looking at the events. “Can change” is also for adding, changing and deleting them. Only you can share, rename or delete the calendar.",
    /** Each gives more than the one before it. */
    roles: { viewer: "Can see", editor: "Can change" },
    done: "Done",
    gains,
    loses,
  },
};
