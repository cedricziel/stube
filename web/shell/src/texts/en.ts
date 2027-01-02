import type { SnapZone } from "../wm/index.ts";
import { upToNine } from "./up-to-nine.ts";

/** The desktop's texts in English, grouped by where they show. */
export const en = {
  /** Said the same way in several places. */
  common: {
    cancel: "Cancel",
    close: "Close",
    closeWindow: "Close window",
    tryAgain: "Try again",
    launcher: "Launcher",
    home: "Home",
    search: "Search",
    apps: "Apps",
    /** The person's own space in Files; the server calls it "Home" in every language. */
    ownFiles: "Home",
    /** Somebody else's own space; without a name when the person may not see it. */
    filesOf: (owner?: string | null) =>
      owner ? `${owner}'s files` : "Shared files",
  },
  systemApps: { search: "Search", settings: "Settings", admin: "Admin" },
  home: {
    photos: {
      from: (from: string) => `New photos from ${from}`,
      title: "New photos",
      line: (count: number, album: string) =>
        `${String(count)} new in ${album}`,
      open: "Open album",
    },
    today: {
      title: "Today",
      /** Under the date. Leaves out an app that is off, and what there is none of. */
      line: (events: number, tasks: number, overdue: boolean) =>
        `Today: ${[
          ...(events
            ? [`${upToNine(events)} ${events === 1 ? "event" : "events"}`]
            : []),
          ...(tasks
            ? [
                `${upToNine(tasks)} ${tasks === 1 ? "task" : "tasks"} ${overdue ? "overdue" : "due"}`,
              ]
            : []),
        ].join(", ")}`,
      more: (count: number, app: string) => `${String(count)} more in ${app}`,
      allDay: "All day",
      until: (time: string) => `Until ${time}`,
      birthday: "Birthday",
      untitled: "Untitled event",
      overdue: "Overdue",
      due: "Due today",
      nobody: "assigned to nobody",
    },
    recent: "Pick up where you left off",
    changed: (age: string) => `Changed ${age}`,
    age: {
      now: "just now",
      minutes: (n: number) => `${String(n)} min ago`,
      hours: (n: number) => `${String(n)} h ago`,
      days: (n: number) => `${String(n)} ${n === 1 ? "day" : "days"} ago`,
    },
    morning: {
      named: (name: string) => `Good morning, ${name}`,
      plain: "Good morning",
    },
    afternoon: {
      named: (name: string) => `Good afternoon, ${name}`,
      plain: "Good afternoon",
    },
    evening: {
      named: (name: string) => `Good evening, ${name}`,
      plain: "Good evening",
    },
  },
  desktop: {
    label: (household: string) => `Desktop of ${household}`,
    unnamed: "Desktop",
    app: "App",
    noApps: "No apps yet",
    noAppsAdmin:
      "This household has no apps to open yet. Turn apps on in Admin, then reload Stube.",
    openAdmin: "Open Admin",
    noAppsMember:
      "This household has no apps to open yet. Ask a household admin to turn some on.",
    updated: "Stube was updated.",
    reload: "Reload",
  },
  /** What a screen reader says after a window changed. */
  said: {
    opened: (window: string) => `${window} window opened`,
    closed: (window: string) => `${window} window closed`,
    focused: (window: string) => `${window} window focused`,
    minimised: (window: string) => `${window} minimised`,
    restored: (window: string) => `${window} restored`,
    snapped: (window: string, zone: SnapZone) =>
      `${window} ${
        {
          left: "snapped to the left half",
          right: "snapped to the right half",
          "top-left": "snapped to the top left quarter",
          "top-right": "snapped to the top right quarter",
          "bottom-left": "snapped to the bottom left quarter",
          "bottom-right": "snapped to the bottom right quarter",
          maximised: "maximised",
        }[zone]
      }`,
  },
  window: {
    menu: "Window menu",
    minimise: "Minimise",
    maximise: "Maximise",
    restore: "Restore",
    move: "Move",
    resize: "Resize",
    snapLeft: "Snap left",
    snapRight: "Snap right",
    moveHint:
      "Move with the arrow keys, Shift for 1 px. Enter to finish, Escape to cancel.",
    resizeHint:
      "Resize with the arrow keys, Shift for 1 px. Enter to finish, Escape to cancel.",
    limit: (most: number) =>
      `Close a window to open another one; ${String(most)} is the limit.`,
  },
  /** An app or an item that does not open. */
  opening: {
    turnedOff: "This app was turned off",
    turnedOffAdvice:
      "It is no longer enabled for this household. The window closes when you use it.",
    stopped: "This app stopped working",
    unfit: "This app can't run in this version of Stube",
    openAnyway: "Open anyway",
    finishFirst: "Finish what you are typing in this window, then try again.",
    notHere: "This app is not available in this household.",
    notInBrowser: (app: string) => `${app} cannot be opened in the browser.`,
    noItem: "This item was not found.",
    noAppForItem: "The app for this item is not available.",
  },
  dock: {
    label: "Dock",
    openApps: "Open apps",
    windows: (count: number) =>
      `${String(count)} ${count === 1 ? "window" : "windows"}`,
    badge: (count: number) => `badge ${String(count)}`,
    windowsOf: (app: string) => `${app} windows`,
    searchWith: (keys: string) => `Search, ${keys}`,
    tasks: "Running tasks",
    tasksShort: "Tasks",
    tasksRunning: (count: number) => `Tasks, ${String(count)} running`,
  },
  player: {
    label: "Now playing",
    show: (song: string, app: string) => `${song}: show in ${app}`,
    play: "Play",
    pause: "Pause",
    next: "Next track",
  },
  account: {
    short: "Account",
    menu: (person: string) => `Account: ${person}`,
    current: (household: string) => `${household} (current)`,
    switchTo: (household: string) => `Switch to ${household}`,
    switchFailed: (household: string) => `Could not switch to ${household}`,
    signOut: "Sign out",
    signOutFailed: "Could not sign out",
    question: (action: string) => `${action}?`,
    otherTabs:
      "Other Stube tabs in this browser will restart. Save any unsaved work in those tabs before continuing.",
    unsaved: (count: number) =>
      `Text in ${count === 1 ? "1 note" : `${String(count)} notes`} is only on this device. Signing out deletes it.`,
    unsavedElsewhere: (count: number) =>
      `${count === 1 ? "1 note is" : `${String(count)} notes are`} in another household. Switch there first to save the text.`,
    saveFirst: "Save first",
    signOutAndDelete: "Sign out and delete",
    notDeleted:
      "You are signed out, but the unsaved text could not be deleted. Clear this browser's data for this address.",
  },
  launcher: {
    field: "Search apps and household content",
    clear: "Clear search",
    showFrom: "Show results from",
    list: "Apps and results",
    all: "All",
    albums: "Albums",
    album: "Album",
    note: "Note",
    /** The German names of the first task lists, by their stored name. */
    firstLists: {} as Record<string, string>,
    /** The title of an event without one. */
    untitled: "Untitled",
    /** Where an event or a contact is kept, by the server's word. The server's line is English. */
    places: null as Record<string, string> | null,
    items: (count: number) =>
      `${String(count)} ${count === 1 ? "item" : "items"}`,
    sharedBy: (person: string) => `Shared by ${person}`,
    showAll: (app: string) => `Show all in ${app}`,
    /** `null` where the number is not known. */
    showEvery: (count: number | null) =>
      count === null ? "Show all" : `Show all ${String(count)}`,
    more: "More results",
    moreAgain: "Try loading more results again",
    searching: "Searching",
    loadingMore: "Loading more results…",
    moreFailed: "More results couldn't be loaded.",
    unavailable: "Search is unavailable.",
    noMatch: (words: string) => `No apps or results match “${words}”.`,
    end: "All results shown.",
    photosReading:
      "Your photos are still being read. Some may be missing here.",
    toMove: "to move",
    toOpen: "to open",
    toClose: "to close",
  },
  notifications: {
    title: "Notifications",
    unread: (count: string) => `Notifications, ${count} unread`,
    failed: "Notifications could not be loaded.",
    refused: "That did not work. Try again.",
    unopened: "That could not be opened. Try again.",
    markAllRead: "Mark all read",
    unreadMark: "Unread:",
    left: "From someone who left",
    dismiss: (notice: string) => `Dismiss: ${notice}`,
    dismissed: "Dismissed",
    olderFailed: "Older notifications could not be loaded.",
    more: "Show more",
    none: "Nothing new.",
    loading: "Loading notifications",
    choose: "What to notify me about",
    saved: "Saved",
    notSaved: "Not saved",
    settingsFailed: "Notification settings could not be loaded.",
  },
  toasts: { label: "Notices", dismiss: "Dismiss" },
  reauth: {
    waiting: "Finish signing in",
    waitingAdvice:
      "Stube is waiting for the sign-in window. If you closed it, cancel and try again.",
    admin: "Sign in as administrator",
    adminAdvice:
      "Administration needs a fresh sign-in with an administrator account.",
    signIn: "Sign in",
    thisApp: "this app",
    allow: (app: string) => `Allow access to ${app}`,
    allowAdvice: (app: string) => `Your sign-in does not include ${app} yet.`,
    allowAction: "Allow access",
    confirm: "Confirm it's you",
    confirmAdvice: "This change needs a recent sign-in.",
    continue: "Continue",
  },
  shortcuts: {
    title: "Keyboard shortcuts",
    keys: "Keys",
    action: "Action",
    or: "or",
    note: (launcher: string) =>
      `Shortcuts other than ${launcher}, F6 and Escape do nothing while you type in a text field.`,
    launcher: "Open the launcher",
    region: "Move between the dock and the window",
    cycle: "Next or previous window",
    app: "Open or focus the n-th dock app",
    maximise: "Maximise the window",
    down: "Restore, then minimise the window",
    snap: "Snap to the left or right half",
    close: "Close the window",
    menu: "Window menu: move and resize with the arrow keys",
    overview: "Show keyboard shortcuts",
    escape: "Close the menu or dialog",
  },
  /** Keys as they are named on the keyboard. */
  keys: { ctrl: "Ctrl", shift: "Shift", space: "Space" },
  backup: {
    full: "The backup destination is full.",
    fullAdvice: "Free space there or choose another destination.",
    failing: "Backups are failing.",
    failingAdvice: "Check the backup service's log.",
    stopped: "Backups have stopped.",
    stoppedAdvice: "Check that the backup service is running.",
    lastGood: (value: number, unit: "hour" | "day") =>
      `The last good one is ${new Intl.NumberFormat("en", {
        style: "unit",
        unit,
        unitDisplay: "long",
      }).format(value)} old.`,
    never: "There is no good backup yet.",
    open: "Open Backups",
    close: "Close backup notice",
  },
};
