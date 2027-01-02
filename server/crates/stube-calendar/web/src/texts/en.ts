import type { AccessGained, AccessKept, Swatch } from "@stube/ui";
import type { Calendar } from "../api.ts";
import type { LeftOut } from "../import.ts";
import type { Span } from "../reminders.ts";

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
  const subject = shareSubject({ who, household, guest, role, raised });
  const now = shareGuest({ who, household, guest, role, raised }, name);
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

const units = {
  daily: "days",
  weekly: "weeks",
  monthly: "months",
  yearly: "years",
};
const span = (count: number, unit: Span) =>
  `${String(count)} ${unit}${count === 1 ? "" : "s"}`;

const amount = (count: number, one: string, many: string) =>
  `${String(count)} ${count === 1 ? one : many}`;
const duration = (seconds: number) => {
  const all = Math.max(1, Math.ceil(seconds));
  return all >= 60
    ? amount(Math.ceil(all / 60), "minute", "minutes")
    : amount(all, "second", "seconds");
};

const shareSubject = ({ who, household }: AccessGained) =>
  household ? "Everyone in your household except guests" : who;
const shareGuest = ({ who, guest }: AccessGained, name: string) =>
  guest ? `${who} is a guest and can’t see “${name}” now. As a member, ` : "";

/** The question before a share of a subscription. */
function gainsSubscription(
  gained: AccessGained,
  name: string,
  events: number | undefined,
  shown: string,
): string {
  const { household } = gained;
  const subject = shareSubject(gained);
  const now = shareGuest(gained, name);
  if (events === 0)
    return `${now || `“${name}” has no events yet. `}${subject} will see what is added${household ? ". That includes people who join later" : ""}.`;
  const all =
    events === undefined
      ? "all events"
      : events === 1
        ? "the 1 event"
        : `all ${shown} events`;
  const later =
    events === 1
      ? ", also what is added later"
      : ", also those that are added later";
  return `${now}${subject} will see ${all} in “${name}”${later}${household ? ", and people who join later too" : ""}.`;
}

/** Calendar in English. */
export const en = {
  calendar: "Calendar",
  calendars: "Calendars",
  untitled: "Untitled",
  cancelled: "Cancelled",
  close: "Close",
  edit: "Edit",
  cancel: "Cancel",
  tryAgain: "Try again",
  refresh: "Refresh",
  /** With the number as the person's region writes it. */
  events,
  /** The calendars that every household has. The server names them the same in every language. */
  names: { shared: "Household", private: "Private" },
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
    earlier: (count: number) =>
      `${events(count, `${String(count)} more`)} earlier`,
    later: (count: number) => `${events(count, `${String(count)} more`)} later`,
  },
  /** The question which days of an event to open. */
  which: {
    description: "This event repeats. What do you want to change?",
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
    refreshNow: "Refresh now",
    newAddress: "New address",
    unsubscribe: "Unsubscribe",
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
    subscribe: "Subscribe to a calendar",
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
    eventRestored: "Event restored",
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
      `This deletes the event${repeats ? " with all its days," : ""} ${where[from]}. It can be brought back for 30 days.`,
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
  unsubscribe: {
    title: (name: string) => `Stop following “${name}”?`,
    description: (
      count: number | undefined,
      shown: string | undefined,
      shared: boolean,
    ) => {
      const go =
        count === 1
          ? "Its 1 event goes from Stube."
          : count
            ? `Its ${shown ?? "events"} go from Stube.`
            : "Its events go from Stube.";
      return [
        go,
        "The calendar itself stays as it is.",
        ...(shared ? ["The others no longer see it."] : []),
        "You can restore it for 30 days under More actions, Deleted calendars.",
        ...(shared ? ["Then only you see it."] : []),
      ].join(" ");
    },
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
    subscription:
      "Its owner has left. You become its owner, so you can share, rename and unsubscribe it. Its events stay read-only. It refreshes again only after you enter a new address. Nobody else gets or loses access.",
    conflict: "This calendar has an owner now.",
    full: "You have added 20 calendars, which is the most that one person can add. A deleted one counts until it is gone for good.",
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
  /** What was deleted from or replaced in one calendar. */
  recent: {
    title: "Recently deleted",
    in: (calendar: string) => `Recently deleted in ${calendar}`,
    description: (calendar: string) =>
      `Events deleted or replaced in ${calendar} can be restored for 30 days.`,
    deleted: (day: string, event: string | null, until: string) =>
      `${event ? `Event on ${event}. ` : ""}Deleted on ${day}. Until ${until}.`,
    replaced: (
      day: string,
      time: string,
      event: string | null,
      until: string,
    ) =>
      `${event ? `Event on ${event}. ` : ""}Version before the change on ${day}, ${time}. Until ${until}.`,
    none: "Nothing was deleted or replaced in this calendar in the last 30 days.",
    loadFailed: "Could not load what was deleted from this calendar.",
    question: (name: string) => `Restore the earlier version of “${name}”?`,
    replaces:
      "If the event is still there, this replaces its current version. The current version is kept in Recently deleted.",
    confirm: "Restore earlier version",
    tooLate: (name: string) => `“${name}” cannot be restored any more.`,
    full: (calendar: string) =>
      `${calendar} is full. Delete an event there before you restore one.`,
    unreadable: (name: string) =>
      `“${name}” cannot be read, so it cannot be restored.`,
    signedOut: "You are signed out. Reload the page and sign in again.",
    unknown:
      "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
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
    nameMissing: "Give the calendar a name.",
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
  subscription: {
    label: "Subscribed",
    state: {
      waiting: "Waiting for the first read",
      failing: "Could not refresh",
      stopped: "No longer refreshed",
      unknown: "Status not known",
    },
    stoppedOwner: "Enter a new address in the calendar’s menu.",
    refreshed: (day: string, time: string) =>
      `Last refreshed ${day} at ${time}`,
    today: "today",
    yesterday: "yesterday",
    on: (date: string) => `on ${date}`,
    server: (server: string, answeredBy?: string | null) =>
      answeredBy ? `${server}, answered by ${answeredBy}` : server,
    privateEvents: (count: number, shown: string) =>
      `${shown} private ${count === 1 ? "event is" : "events are"} not shown`,
    skippedEvents: (count: number, shown: string) =>
      `${shown} ${count === 1 ? "event" : "events"} could not be read`,
    problems: {
      address:
        "Stube does not read this address. It only reads public HTTPS addresses. Enter a new address in the calendar’s menu.",
      unreachable:
        "Stube could not reach the server. It tries again every hour. Check the address at the publisher, or enter a new address in the calendar’s menu.",
      answer:
        "The server answered with an error. Stube tries again every hour. Try again later with Refresh now, or check the address at the publisher.",
      not_calendar:
        "The address does not lead to a calendar. The answer may be a web page. Enter the address of the calendar file in the calendar’s menu.",
      too_large:
        "The calendar is too large for Stube. Ask the publisher for a smaller calendar, or enter another address.",
      damaged:
        "This calendar cannot be read fully. Nothing was changed. Ask the publisher to check the file.",
      no_uid:
        "The calendar has an event without a usable ID. Nothing was changed. Ask the publisher to give every event a UID.",
      private:
        "Stube cannot tell which events are private, so it did not read this calendar. Nothing was changed. Ask the publisher to mark private events clearly.",
      empty:
        "The calendar is empty, so Stube kept its events. The publisher may have cleared it by mistake. Ask the publisher, or unsubscribe in the calendar’s menu.",
      delayed:
        "Stube could not read this calendar for some time. It tries again every hour.",
      sealed:
        "Stube cannot open the stored address. The events stay. Enter a new address in the calendar’s menu.",
      unknown:
        "Stube could not refresh this calendar. Try again later with Refresh now, or enter a new address in the calendar’s menu.",
    },
    address: "Address",
    addressNote:
      "The server can pass Stube on to another public server. Each of them learns your home’s internet address.",
    newAddress: {
      title: (name: string) => `New address for “${name}”`,
      description:
        "The name, colour and shares stay. Stube stops reading the old address and reads the new one. Until the first good read, the old events stay; after it, they are those of the new address.",
      save: "Change address",
      invalid:
        "Give the HTTPS address of a public calendar. It must not need a user name or password, and it must not be in the home network.",
      signedOut:
        "You are signed out, so the address cannot be saved here. Reload the page and sign in again.",
      tooOld:
        "This attempt is too old to repeat, and may have worked. Check whether the new address is in use before you try again.",
      unknown:
        "Could not confirm the change. The address may already be saved. Try again: it is changed only once.",
    },
    subscribe: {
      title: "Subscribe to a calendar",
      about:
        "Only you see this calendar in Stube, and you can share it afterwards.",
      secret: "The address can hold a secret. Stube does not show it again.",
      notAdded: "Nothing was added.",
      save: "Subscribe",
      guest: "Only members of the household can subscribe to a calendar.",
      back: "Back to calendar",
      nameInvalid:
        "Give the calendar a name of 1 to 60 characters, without invisible characters, and not Private or Household.",
      check: "Check the fields and try again.",
      full: "You have added 20 calendars, which is the most that one person can add. A deleted one counts until it is gone for good.",
      signedOut:
        "You are signed out, so the calendar cannot be subscribed here. Reload the page and sign in again.",
      tooOld:
        "This attempt is too old to repeat, and may have worked. Look at your calendars before you try again.",
      unknown:
        "Could not confirm the subscription. The calendar may already be there. Try again: it is added only once.",
      refusedLeft:
        "The calendar was not added. Subscribe again, and check the address and the name.",
      unknownLeft:
        "It is not clear whether the subscription worked. The calendar may already be there. Look at your calendars before you subscribe again.",
    },
    refreshing: "Refreshing…",
    rateLimited: (seconds: number) =>
      `You asked Stube to read calendars too often. You can ask again in ${duration(seconds)}.`,
    refreshFailed:
      "Could not ask Stube to read the calendar. Check your connection and try again.",
    followFailed:
      "Could not load the calendars while waiting for the new events.",
    announce: {
      reading: (name: string) => `Stube is reading “${name}”.`,
      address: (name: string) =>
        `The address was changed. Stube is reading “${name}”.`,
      updated: (name: string) => `“${name}” was updated.`,
      failed: (name: string) => `“${name}” could not be updated.`,
      waiting: (name: string) => `Stube is still reading “${name}”.`,
      checked: (name: string) => `Nothing new from “${name}” so far.`,
    },
    sharing: {
      description:
        "People you share it with can only see its events. Only you can share, rename or unsubscribe.",
      gains: gainsSubscription,
    },
  },
  /** An event, as the form and its details name it. */
  event: {
    onlyDay: (day: string) => `Only ${day}`,
    allDays: "All days of this event. The dates are of the first one.",
    following: (day: string) =>
      `This and all following days, from ${day}. The days before it stay as they are.`,
    unreadable:
      "Stube cannot show the details of this event. The app that made it can.",
    unreadableChange:
      "Stube cannot show the details of this event. Change it in the app that made it. You can delete it here.",
    readOnly: (calendar: string) =>
      `You can see events in ${calendar}, but not change them.`,
    subscribed:
      "This event comes from a subscribed calendar, so it cannot be changed here.",
    ask: (owner: string) => `Ask ${owner} if you need to.`,
    askOwner: "Ask the person who shares it.",
  },
  /** The fields of an event, and what is in them. */
  fields: {
    title: "Title",
    calendar: "Calendar",
    allDay: "All day",
    firstDay: "First day",
    lastDay: "Last day",
    startsOn: "Starts on",
    startsAt: "Starts at",
    endsOn: "Ends on",
    endsAt: "Ends at",
    when: "When",
    /** With both the day and the time. */
    starts: "Starts",
    ends: "Ends",
    timeZone: "Time zone",
    changeTimeZone: "Change time zone",
    /** The time of a zone, such as "Europe/Berlin". */
    zoneTime: (zone: string) => `${zone} time`,
    everywhere: "Local time everywhere",
    twoZones: (start: string, end: string) =>
      `Starts in ${start}, ends in ${end}`,
    repeats: "Repeats",
    reminders: "Reminders",
    place: "Place",
    notes: "Notes",
    none: "None",
  },
  /** What the form asks for before anything is sent. */
  wrong: {
    title: "Enter a title.",
    years: "Choose a date from 1800 to 2200.",
    start: "Enter when it starts.",
    end: "Enter when it ends.",
    endFirst: "End after the start.",
    interval: "Enter 1 to 999.",
    until: "Choose a date on or after the start.",
    count: "Enter 1 to 9,999.",
    reminderLate:
      "This is after the start. Choose another time or no reminder.",
    reminderTwice: "There is already a reminder at this time.",
  },
  repeat: {
    never: "Does not repeat",
    daily: "Every day",
    weekly: "Every week",
    monthly: "Every month",
    yearly: "Every year",
    /** A rule that the form cannot show. */
    custom: "By its own rule",
    customBefore: "By its own rule, as before",
    before: "As before",
    interval: {
      daily: "Every how many days",
      weekly: "Every how many weeks",
      monthly: "Every how many months",
      yearly: "Every how many years",
    },
    every: (interval: string, unit: keyof typeof units) =>
      `Every ${interval} ${units[unit]}`,
    on: (days: string) => `on ${days}`,
    until: (day: string) => `until ${day}`,
    times: (count: number) => `${String(count)} times`,
    weekdays: "On these days",
    stops: "Stops",
    stopsNever: "Never",
    stopsUntil: "After a date",
    stopsCount: "After a number of times",
    lastDay: "Last possible day",
    count: "How many times",
    shortMonths: (day: number) =>
      `Months without a day ${String(day)} are left out.`,
    leapYears: "Only leap years have February 29. Other years are left out.",
  },
  reminders: {
    label: "Reminders",
    /** The line of a reminder, counted from the second one on. */
    one: (number: number) =>
      number > 1 ? `Reminder ${String(number)}` : "Reminder",
    none: "No reminder",
    add: "Add another reminder",
    rings: (alone: boolean) =>
      `Rings on phones and computers that have this calendar${
        alone ? "" : ", for everyone who has it"
      }. Stube itself does not ring.`,
    own: (days: number) =>
      days === 1
        ? "1 day was changed on its own. It keeps its own reminders."
        : `${String(days)} days were changed one by one. They keep their own reminders.`,
    otherApp: "Set by another app",
    otherAppStays:
      "A phone or another app added a reminder. It stays as it is.",
    atStart: "At the start",
    before: (count: number, unit: Span) => `${span(count, unit)} before`,
    after: (count: number, unit: Span) =>
      `${span(count, unit)} after the start`,
    /** For whole days, with a time of the day. */
    onDay: (time: string) => `On the day at ${time}`,
    dayBefore: (count: number, unit: Span, time: string) =>
      `${span(count, unit)} before at ${time}`,
    dayAfter: (count: number, unit: Span, time: string) =>
      `${span(count, unit)} after at ${time}`,
  },
  /** What happens to a form. */
  form: {
    save: "Save",
    keep: "Keep editing",
    entered: "You had entered:",
    dayGone: "This event is not on that day any more, so nothing was saved.",
    gone: "This event is not in the calendar any more, so nothing was saved.",
    newer: {
      saved:
        "Someone else changed this event in the meantime, so nothing was saved. This is the newer version.",
      moved:
        "Someone else changed this event in the meantime, so nothing was moved. This is the newer version.",
      deleted:
        "Someone else changed this event in the meantime, so nothing was deleted. This is the newer version.",
    },
    idle: "Nothing is changed yet. Enter it again and save, or choose Cancel to keep the newer version.",
    moveSomewhere: "Move to …",
    saveFirst: "Save your changes before you move it.",
    nothingSaved: "Nothing was saved.",
    tooOld:
      "This save is too old to repeat, and may have worked. Look for the event in the calendar before you save again.",
    cannotChange: (calendar: string) =>
      `You cannot change events in ${calendar} any more, so nothing was saved.`,
    cannotUse: (calendar: string) =>
      `You cannot use ${calendar} any more, so nothing was moved.`,
    signedOut:
      "You are signed out, so nothing can be saved here. What you entered stays on this page. Copy what you need, then reload the page and sign in again.",
    changeUnknown:
      "Could not confirm the save. The change may already be in the calendar. Try again: it is made only once.",
    addUnknown:
      "Could not confirm the save. The event may already be in the calendar. Try again: it is added only once.",
    failed: "Could not save. Check your connection and try again.",
    /** The save would undo changes of single days. */
    lose: {
      title: (days: number) =>
        days === 1
          ? "Lose 1 changed day?"
          : `Lose ${String(days)} changed days?`,
      description: (days: number) =>
        `${days === 1 ? "This day was" : "These days were"} changed, added or deleted one by one. The new start or repeat replaces that`,
      save: "Save anyway",
    },
    discard: {
      title: "Discard what you entered?",
      description: "It is not saved.",
      do: "Discard",
    },
  },
  /** Importing a file. `count` is a number of events; `shown` is it in words, as `events` says it. */
  import: {
    title: "Import a calendar",
    intro:
      "In your other calendar, export the calendar as an .ics file. Choose that file here. You see what it would add before anything is saved.",
    into: "Import into",
    file: "Calendar file",
    choose: "Choose file",
    chooseOther: "Choose another file",
    reading: "Reading the file",
    readingNote: "Reading the file. Nothing is saved yet.",
    importing: "Importing",
    importingNote: (shown: string) =>
      `Importing ${shown}. This can take a minute.`,
    new: (count: number, number: string) =>
      count
        ? `${number} new ${count === 1 ? "event" : "events"}`
        : "No new events",
    same: (count: number, shown: string) =>
      `${shown} ${count === 1 ? "is" : "are"} already there`,
    different: (count: number, shown: string) =>
      `${shown} ${count === 1 ? "is" : "are"} already there, but the file differs`,
    keep: "Keep them as in Stube",
    replace: "Replace them with the file",
    replaceNote: "Changes made in Stube since then are lost",
    withPrivate: (shown: string) => `Also import ${shown} marked private`,
    withUnclearPrivate: (count: number, shown: string) =>
      count === 1
        ? `Also import ${shown}, which may be private`
        : `Also import ${shown}, some of which may be private`,
    withUnclearNote: "Others can then see private events too.",
    withPrivateNote: "They are not private any more then.",
    do: (shown: string) => `Import ${shown}`,
    nothing: "Nothing to import",
    finished: "Import finished",
    added: (shown: string, calendar: string) => `${shown} added to ${calendar}`,
    replaced: (shown: string) => `${shown} replaced`,
    wasSame: (count: number, shown: string) =>
      `${shown} ${count === 1 ? "was" : "were"} already there`,
    kept: (shown: string) =>
      `${shown} kept as in Stube, although the file differs`,
    show: "Show calendar",
    tooLarge:
      "This file is larger than 32 MiB. Save a shorter time from the other calendar.",
    unreadable: "This file could not be read. Choose it again.",
    signedOut:
      "You are signed out, so nothing can be imported here. Reload the page, sign in again and choose the file again. Events that are already there are not added twice.",
    unknown:
      "No answer arrived, so the events may already be in the calendar. Try again: events that are already there are not added twice.",
    checkFailed:
      "Could not check the file. Check your connection and try again. Nothing was imported.",
    leftOut: "Left out",
    line: (number: string) => `Line ${number}`,
    noTitle: "Without a title",
    more: (number: string) => `and ${number} more`,
    /** Why something in the file is left out. */
    reasons: {
      private: {
        one: "event marked private",
        many: "events marked private",
        why: "They stay out of a calendar that others can see unless you include them.",
      },
      may_be_private: {
        one: "event that may be private",
        many: "events that may be private",
        why: "Stube cannot tell which events in this file are private. They stay out of a calendar that others can see unless you include them.",
      },
      task: {
        one: "task",
        many: "tasks",
        why: "A calendar holds only events.",
      },
      journal: {
        one: "journal entry",
        many: "journal entries",
        why: "A calendar holds only events.",
      },
      repeated: {
        one: "repeated event",
        many: "repeated events",
        why: "The file has the same event before.",
      },
      too_large: {
        one: "event that is too large",
        many: "events that are too large",
        why: "They have more text or changed days than Stube can store.",
      },
      unreadable: {
        one: "damaged entry",
        many: "damaged entries",
        why: "Stube cannot read them. Look at them in the other calendar.",
      },
      other: {
        one: "other entry",
        many: "other entries",
        why: "They are not events.",
      },
    } satisfies Record<
      LeftOut["reason"],
      { one: string; many: string; why: string }
    >,
  },
};
