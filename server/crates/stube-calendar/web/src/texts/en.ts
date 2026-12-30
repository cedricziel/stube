const events = (count: number, shown = String(count)) =>
  `${shown} ${count === 1 ? "event" : "events"}`;

/** Calendar in English. */
export const en = {
  calendar: "Calendar",
  calendars: "Calendars",
  untitled: "Untitled",
  close: "Close",
  cancel: "Cancel",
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
    eventGone: (title: string) =>
      `“${title}” is not in the calendar any more.`,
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
};
