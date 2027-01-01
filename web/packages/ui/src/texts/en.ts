import { gains, loses } from "../share-questions.ts";

/** The texts built into the shared components, in English. */
export const en = {
  loading: "Loading",
  choose: "Choose…",
  breadcrumb: "Breadcrumb",
  problem: { signin: "Sign in", retry: "Try again", reload: "Reload" },
  restore: {
    action: "Restore",
    item: (name: string) => `Restore ${name}`,
    close: "Close",
    cancel: "Cancel",
    more: "Show more",
  },
  share: {
    title: (name: string) => `Share “${name}”`,
    about: (kind: string, many: string) =>
      `“Can see” is for looking at the ${many}. “Can change” is also for adding, changing and deleting them. Only you can share, rename or delete the ${kind}.`,
    see: "Can see",
    change: "Can change",
    done: "Done",
    choose: "Choose a person",
    label: "Sharing",
    loading: "Loading sharing",
    /** The panel itself did not arrive. */
    missing: "Sharing could not be loaded. Reload the page to try again.",
    unread: "Sharing could not be loaded.",
    forbidden: "Only people who can share this item see who has access.",
    cancel: "Cancel",
    canView: "Can view",
    canEdit: "Can edit",
    everyone: "Everyone in the household",
    everyoneNote:
      "“Everyone in the household” also includes people who join later. Guests cannot see it.",
    /** Everyone in it, guests too. */
    allOf: (household: string | undefined) =>
      `${household ?? "Household"}, everyone`,
    membersOf: (household: string | undefined) =>
      `${household ?? "Household"}, members`,
    someone: "Someone",
    guest: "Guest, can’t see this now",
    through: (role: string) => `${role} through “Everyone in the household”`,
    onlyYou: "Only you",
    nobody: "Not shared with anyone at home",
    with: "Share with",
    person: "Person",
    access: "Access",
    accessOf: (who: string) => `Access for ${who}`,
    removeOf: (who: string) => `Remove access for ${who}`,
    share: "Share",
    stop: "Stop sharing",
    give: "Give access",
    membersUnread: "Household members could not be loaded.",
    /** With what the server said, if it did. */
    failed: (action: string, reason: string | undefined) =>
      reason === undefined ? `${action}.` : `${action}: ${reason}`,
    notShared: "The item could not be shared",
    notChanged: "The access could not be changed",
    notRemoved: "Access could not be removed",
    removedMeanwhile: (who: string) =>
      `${who}’s access was removed meanwhile, so it was not changed.`,
    changedMeanwhile: (who: string) =>
      `${who}’s access was changed meanwhile. Check it and choose again.`,
    /** The questions before someone gets or loses a collection. */
    gains,
    loses,
  },
  links: {
    view: "View link",
    upload: "Upload request",
    until: (day: string | undefined, password: boolean) =>
      `${day === undefined ? "Never expires" : `Expires ${day}`}${password ? " · Password" : ""}`,
    /** Before `until`, on the link whose address the panel still shows. */
    justMade: "Just made",
    revoke: "Revoke link",
    end: "End link",
    existing:
      "You already have a link here. Its address cannot be shown again: end it, or make a new one.",
    link: "Link",
    new: "New link",
    create: "Create link",
    notCreated: "The link could not be created",
    copy: "Copy link",
    copied: "Link copied.",
    notCopied: "The link could not be copied. Select it and copy it yourself.",
    once: "Copy it now: the link is shown only once.",
    password: "Password (optional)",
    passwordRule: "At least 12 characters.",
    lasts: "Expires after",
    days: (count: number) => `${String(count)} ${count === 1 ? "day" : "days"}`,
  },
  form: {
    save: "Save",
    wholeNumber: "Enter a whole number.",
    number: "Enter a number.",
    atLeast: (least: number) => `Enter ${String(least)} or more.`,
    atMost: (most: number) => `Enter ${String(most)} or less.`,
    apiOnly: "This setting can only be changed through the API.",
  },
  stat: {
    loading: (label: string) => `Loading ${label}`,
    same: "No change",
    more: (by: string) => `Increase ${by}`,
    less: (by: string) => `Decrease ${by}`,
  },
  table: {
    actions: "Actions",
    selected: (count: number) => `${String(count)} selected`,
    export: "Export current filters as CSV",
    clearFilters: "Clear all filters",
    select: "Select",
    selectRow: "Select row",
    filter: (column: string) => `Filter ${column}`,
    loading: "Loading…",
    none: "No results",
    loadingMore: "Loading more…",
    loadingResults: "Loading more results",
  },
  list: {
    selected: (count: number) => `${String(count)} selected`,
    loadingMore: "Loading more",
    moreFailed: "The rest of the list could not be loaded.",
  },
  uploads: {
    title: "Uploads",
    all: "All uploads",
    sending: (count: number) =>
      `Uploading ${String(count)} ${count === 1 ? "file" : "files"}`,
    failed: (count: number) =>
      count === 1 ? "Upload failed" : `${String(count)} uploads failed`,
    failedCount: (count: number) => `${String(count)} failed`,
    done: (done: number, all: number) =>
      `${String(done)} of ${String(all)} uploaded`,
    preparing: "Preparing upload",
    preparingRow: (percent: number) => `Preparing… ${String(percent)}%`,
    percent: (percent: number) => `${String(percent)}%`,
    clear: "Clear list",
    pause: "Pause uploads",
    resume: "Resume uploads",
    retry: "Retry",
    retryRow: (file: string) => `Retry ${file}`,
    cancelRow: (file: string) => `Cancel ${file}`,
    cancelled: "Cancelled",
    progress: (file: string) => `${file} uploaded`,
  },
};
