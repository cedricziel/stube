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
  },
  share: {
    title: (name: string) => `Share “${name}”`,
    about: (kind: string, many: string) =>
      `“Can see” is for looking at the ${many}. “Can change” is also for adding, changing and deleting them. Only you can share, rename or delete the ${kind}.`,
    see: "Can see",
    change: "Can change",
    done: "Done",
    choose: "Choose a person",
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
