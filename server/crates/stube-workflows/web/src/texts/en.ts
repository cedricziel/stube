/** Workflows in English. */
export const en = {
  values: {
    decimal: (stored: string) => stored,
  },
  buttons: {
    tryAgain: "Try again",
    refresh: "Refresh",
  },
  list: {
    title: "Workflows",
    loading: "Loading rules",
    loadFailed: "Could not load your rules",
    moreFailed: "Could not load more rules",
    empty: "No rules yet",
    start: "Rules can be set up through an assistant for now.",
    yours: "Your rules",
    more: "Load more rules",
    on: "On",
    off: "Off",
    turnOn: "Turn on",
    turnOff: "Turn off",
    turnedOn: "Rule turned on.",
    turnedOff:
      "Rule turned off. Additions that were still waiting are cancelled.",
    stopped: "You can no longer see the table or list of this rule.",
    changed: "The rule changed meanwhile. Its new state is shown.",
    notConfirmed: "Could not confirm. Try again: it happens only once.",
    tooOld: "This attempt is too old to repeat. Check the list for its state.",
    tableAndList: (table: string, list: string) => `${table} → ${list}`,
    unknownTable: "a table you cannot see",
    unknownList: "a shopping list you cannot see",
    unnamed: "Rule without a name",
  },
  confirm: {
    title: "Turn on rule",
    action: "Turn on rule",
    cancel: "Cancel",
  },
  review: {
    condition: (stock: string, row: string, minimum: string) =>
      `When ${stock} of ${row} falls below ${minimum}`,
    values: (stock: string, minimum: string) =>
      `(now ${stock}, minimum ${minimum})`,
    effect: (item: string, list: string) => `${item} is added to ${list}.`,
    now: "Nothing is added now. It happens each time the stock falls from the minimum or more to below it.",
    below:
      "The stock is already below the minimum. Raise it to the minimum or more first.",
    missing: "Fill in both number values in the row first.",
  },
  audience: {
    household: "Everyone in this household except guests can see this list.",
    people: "Only some people in the household can see this list.",
    you: "Only you can see this list.",
    unknown: "Other people may see this list.",
  },
  row: {
    unnamed: "Row without a name",
  },
  problems: {
    validation: "Check the fields and try again.",
    forbidden: "You can no longer do that.",
    notFound: "That is no longer available.",
    conflict: "The rule changed meanwhile. Check it and try again.",
    precondition: "The rule changed meanwhile. Check it and try again.",
    unauthenticated: "Your session ended. Sign in again.",
    rateLimited: "Too many requests. Try again in a moment.",
    notReady: "Not ready yet. Try again in a moment.",
    failed: "That did not work.",
  },
};
