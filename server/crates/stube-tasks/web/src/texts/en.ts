const tasks = (count: number) =>
  count === 1 ? "1 task" : `${String(count)} tasks`;

/** Who sees a list, from how many others there are and the names that are known. */
function people(others: number | undefined, named: readonly string[]): string {
  if (others === undefined) return "You and other people";
  const shown = named.slice(0, 3);
  const rest = others - shown.length;
  const more = `${String(rest)} other ${rest === 1 ? "person" : "people"}`;
  const all = ["You", ...shown, ...(rest ? [more] : [])];
  return `${all.slice(0, -1).join(", ")} and ${all.at(-1) ?? ""}`;
}

/** Who sees a task after a move. */
export type Seen =
  | { by: "you" }
  | { by: "people"; who: string; others: boolean }
  | { by: "household"; change: boolean };

/** What a person who opens the deleted tasks sees of them. */
export type SeenDeleted = "you" | "owner" | "guest" | "all";

export const en = {
  title: "Tasks",
  page: "Household tasks",
  nav: "Household lists",
  cancel: "Cancel",
  save: "Save",
  delete: "Delete",
  edit: "Edit",
  editNamed: (name: string) => `Edit ${name}`,
  refresh: "Refresh",
  /** The button that holds what is done now and then with a list. */
  more: "More actions",
  /** In place of the date of a task that is due around today. */
  due: { overdue: "Overdue", today: "Today", tomorrow: "Tomorrow" },
  /** A day given as `2026-12-31`. */
  day: (stored: string) => stored,
  /**
   * What a list is called: the private one has its name from the server, and `first` says
   * which of the first two lists it is.
   */
  listName: ((name) => name) as (
    name: string,
    isPrivate: boolean,
    first?: string | null,
  ) => string,
  groups: {
    you: "Only you",
    people: "Shared with some people",
    household: "Shared with the household",
    all: "Lists",
  },
  /** Said after the name of a list where the groups have no heading. */
  mark: {
    you: " · Only you",
    from: (owner: string | undefined) => ` · From ${owner ?? "someone else"}`,
    shared: " · Shared",
    ownerless: " · Its owner has left",
  },
  lists: {
    new: "New list",
    edit: "Edit list",
    delete: "Delete list",
    share: "Share",
    shareNamed: "Share list",
    leave: "Leave list",
    takeOver: "Take over list",
    open: "Open",
    deleted: "Deleted lists",
    choose: "Choose a list to see its tasks.",
    empty: "Your list is empty.",
    denied: "You no longer have access to this list.",
    connect: "Connect a phone",
    connectElsewhere:
      "Open Settings on the web and choose App passwords and tokens.",
  },
  audience: {
    people,
    you: (change: boolean) =>
      `Only you can see ${change ? "and edit " : ""}the tasks in this list.`,
    chosen: (who: string) => `${who} can see the tasks in this list.`,
    everyone:
      "Everyone in this household except guests can see the tasks in this list.",
    edit: (one: boolean) =>
      `Everyone in this household except guests can see and edit ${one ? "this list" : "these lists"}.`,
    onlyLook: (owner: string | undefined) =>
      `${owner ?? "Its owner"} lets you only look at it.`,
    more: (owner: string | undefined) =>
      `${owner ?? "Its owner"} can share it with more people.`,
    /** `look`: the person cannot change it. `take`: the person can become its owner. */
    ownerless: (look: boolean, take: boolean) =>
      `${look ? "You can only look at it. " : ""}Its owner has left.${take ? " You can take it over." : ""}`,
  },
  form: {
    name: "List name",
    tooLong: "Use 80 characters or fewer.",
    who: "Who sees it",
    you: "Only you",
    household: "Everyone in your household",
    householdAbout:
      "Except guests. They can also change the tasks and the list.",
    create: "Create",
  },
  task: {
    label: "Task",
    placeholder: "What needs doing?",
    add: "Add",
    weekly: "Repeat weekly",
    due: "Due date",
    assigned: "Assigned to",
    unassigned: "Unassigned",
    name: "Name",
    many: "Tasks, one on each line",
    addMany: (count: number) =>
      `Add ${String(count)} ${count === 1 ? "task" : "tasks"}`,
    tooMany: (count: number) =>
      `Add at most 100 tasks at once. These are ${String(count)}.`,
    tooLong: (line: number, start: string) =>
      `Task ${String(line)} has more than 200 characters: “${start}…”`,
    /** Before the day under a weekly task; without a person in a list that only one sees. */
    due_on: (who: string | undefined) =>
      `Weekly · ${who === undefined ? "" : `${who} · `}`,
    onPhone: "Change its name and date in your reminders or calendar app.",
    saveFirst: "Save your changes before you move it.",
  },
  complete: {
    done: "Complete",
    takeOver: "Complete and take over",
    undo: "Undo",
    /** The box before the task, for a screen reader. */
    named: (name: string, takeOver: boolean) =>
      `${takeOver ? "Complete and take over" : "Complete"} ${name}`,
    /** Why one of several ticks was not made. */
    refused: (name: string, why: string) => `“${name}”: ${why}`,
    lost: (name: string, waiting: number) =>
      `Couldn’t confirm the change to “${name}”.${
        waiting
          ? ` ${String(waiting)} more ${waiting === 1 ? "change waits" : "changes wait"}.`
          : ""
      }`,
    /** Under a weekly task that nobody has. */
    takes: "Whoever completes it takes it over.",
    onPhone: (done: boolean): string =>
      done
        ? "Reopen it in your reminders or calendar app."
        : "Tick it off in your reminders or calendar app.",
  },
  completed: {
    title: (count: number) => `Completed (${String(count)})`,
    clear: "Clear completed",
    cleared: (count: number) =>
      `Cleared ${String(count)}${count === 1 ? " completed task." : " completed tasks."}`,
    undo: "Undo clear",
    none: "There was nothing left to clear.",
  },
  menu: {
    of: (name: string) => `Actions for ${name}`,
    move: "Move to …",
    moveTo: (list: string) => `Move to ${list}`,
    /** Names the menu that has only the lists. */
    moveOf: (name: string) => `Move ${name} to`,
  },
  move: {
    title: (name: string, list: string) => `Move “${name}” to ${list}?`,
    action: (list: string) => `Move to ${list}`,
    done: (name: string, list: string) => `Moved “${name}” to ${list}.`,
    seen: (seen: Seen) =>
      seen.by === "you"
        ? "Only you will see it. It disappears for the others."
        : seen.by === "people"
          ? `${seen.who} will see it.${seen.others ? " It disappears for everyone else." : ""}`
          : `Everyone in your household except guests will see${seen.change ? " and can change it." : " it."}`,
    notes: " What you added on your phone, such as notes, goes with it.",
    yours: " It becomes your task.",
  },
  did: {
    deleted: (name: string) => `Deleted “${name}”.`,
    undoDelete: "Undo delete",
    restored: (name: string) => `Restored “${name}”.`,
    listRestored: (name: string) => `Restored the list “${name}”.`,
    listDeleted: (name: string, restorable: boolean) =>
      `Deleted the list “${name}”.${restorable ? " You can restore it under Deleted lists." : ""}`,
    left: (name: string) => `Left the list “${name}”.`,
  },
  state: {
    unconfirmed: "Couldn’t confirm the change.",
    retry: "Retry",
    saving: "Saving…",
    refreshing: "Refreshing…",
    invalid: "Check the details and try again.",
    conflict:
      "This list changed. Check the latest version before trying again.",
    stale: "Couldn’t refresh. The list may be out of date.",
  },
  problems: {
    taskGone: "That task was already removed.",
    listGone: "That list was removed.",
    listAlreadyGone: "That list was already removed.",
    taskOrListGone: "That task or list was removed.",
    undoGone: "Undo is no longer possible.",
    notShared: "This list is not shared with you any more.",
    tooLate: (name: string) => `“${name}” cannot be restored any more.`,
    notEmpty:
      "This list still has tasks. Delete or clear them, then try again.",
    denied: "You cannot do this any more, so nothing was changed.",
    tooMany:
      "You have 20 lists of your own, which is the most that one person can have. A deleted one counts for 30 days.",
    assignee: "This person cannot change this list. Choose someone who can.",
    /** The server refused what was typed and said why, in English. */
    refused: (reason: string) => reason,
    listChanged: (name: string) =>
      `Someone else changed this list. It is now “${name}”.`,
    taskChanged: (now: string) =>
      `Someone else changed this task. It is now ${now}.`,
  },
  /** A task as it is now, inside `taskChanged`. */
  now: {
    once: (name: string, done: boolean) =>
      `“${name}”${done ? ", completed" : ""}`,
    weekly: (name: string, who: string | undefined, day: string) =>
      `“${name}”, ${who === undefined ? "" : `${who}, `}${day}`,
  },
  deleteList: {
    title: (name: string) => `Delete “${name}”?`,
    about: (count: number, shared: boolean) =>
      (count
        ? `This deletes the list with its ${tasks(count)}.`
        : "This deletes the list. It has no tasks.") +
      (shared ? " The others no longer see it." : "") +
      " You can restore it for 30 days under Deleted lists." +
      (shared ? " Then only you see it." : ""),
  },
  leave: {
    title: (name: string) => `Leave “${name}”?`,
    people: (name: string, owner: string | undefined, ownerless: boolean) =>
      `You no longer see “${name}” and its tasks, also on your phones. ${ownerless ? "It has no owner now who could share it with you again." : `Only ${owner ?? "its owner"} can share it with you again.`}`,
    household: (name: string, change: boolean) =>
      `This ends only the share with your name. You still see “${name}”, because the whole household has it${change ? ", but you may no longer be able to change it" : ""}.`,
  },
  /** A list whose owner has left gets a new one. */
  takeOver: {
    title: (name: string) => `Take over “${name}”?`,
    /** `change`: the person can change its tasks already. */
    about: (change: boolean) =>
      `Its owner has left. You become its owner, so you can ${change ? "" : "change its tasks, and "}share, rename and delete it. Nobody else gets or loses access.`,
    done: (name: string) => `The list “${name}” is yours now.`,
    taken: "This list has an owner now.",
  },
  /** For the sharing panel. */
  share: { kind: "list", one: "task", many: "tasks" },
  /** What the roles allow; empty where the shared sentence fits. */
  shareAbout: "",
  deletedLists: {
    title: "Deleted lists",
    about:
      "You can restore a list for 30 days, with all its tasks. Only you see it.",
    row: (count: number, until: string | undefined) =>
      tasks(count) + (until === undefined ? "" : `, until ${until}`),
    none: "You have no deleted lists.",
  },
  recent: {
    title: "Recently deleted",
    about: (seen: SeenDeleted) =>
      `You can restore a task for 30 days. ${
        {
          you: "Only you see this.",
          owner:
            "The others see only what was deleted while they could see the list.",
          guest: "You see what was deleted since the list was shared with you.",
          all: "Everyone who can use this list sees this.",
        }[seen]
      }`,
    several: (count: number) => `${String(count)} completed tasks`,
    until: (day: string) => `Can be restored until ${day}`,
    severalUntil: (names: readonly string[], more: number, day: string) =>
      `${names.join(", ")}${more > 0 ? ` and ${String(more)} more` : ""}, until ${day}`,
    none: "Nothing was deleted from this list in the last 30 days.",
    unread: "Could not load the deleted tasks.",
    unknown:
      "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
  },
};
