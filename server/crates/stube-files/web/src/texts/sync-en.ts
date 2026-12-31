type Unit = "minute" | "hour" | "day";

/** Which Macs keep a folder in sync, in English. */
export const sync = {
  check: "Check desktop sync",
  checking: "Checking desktop sync…",
  /** What the computer reported last. */
  report: {
    none: "No desktop report yet.",
    unavailable: "Desktop report unavailable.",
    checked: "Desktop reported a completed check.",
    conflict: "Desktop reported a conflict.",
    pending: "Desktop reported pending changes.",
    disconnected: "Desktop reported a disconnect.",
    unknown: "Unknown desktop state.",
    /** `summary` is one of the sentences above. */
    received: (summary: string, date: string) => `${summary} Received ${date}.`,
    old: (detail: string) => `Out of date. ${detail}`,
  },
  /** What the person called the Mac; its code follows. */
  macs: {
    home: "Home Mac",
    work: "Work Mac",
    travel: "Travel Mac",
    shared: "Shared Mac",
    other: "Other Mac",
  },
  list: {
    title: "Macs for this folder",
    checking: "Checking Macs…",
    unavailable: "Mac list unavailable.",
    none: "No Mac has reported for this folder.",
    requested:
      "Stop requested, not yet confirmed. This Mac may keep syncing until it checks in. Its copies stay.",
    stopped: "Stopped. This Mac reported the disconnect and keeps its copies.",
  },
  /** `null`: less than a minute ago. */
  contact: (ago: readonly [number, Unit] | null, quiet: boolean) =>
    `${quiet ? "No recent contact. " : ""}Last contact ${ago === null ? "less than a minute" : `${String(ago[0])} ${ago[1]}${ago[0] === 1 ? "" : "s"}`} ago.`,
  stop: {
    open: "Stop syncing…",
    openNamed: (mac: string) => `Stop syncing ${mac}`,
    title: (mac: string) => `Stop folder sync on ${mac}?`,
    about: (folder: string) =>
      `Only this Mac is asked to stop syncing “${folder}”. It may keep syncing until it receives the request: a closed or offline Mac stops at its next check. It keeps its copies.`,
    signOut:
      "This does not sign the Mac out. To do that, use Sessions and devices in Settings.",
    cancel: "Cancel",
    stop: "Stop syncing",
    asking: (mac: string) => `Asking ${mac} to stop…`,
    already: (mac: string) => `${mac} had already stopped.`,
    asked: (mac: string) => `Stop requested for ${mac}.`,
    /** An earlier try may have arrived. */
    refused: (mac: string) =>
      `The server refused the request to stop ${mac}. Check its state before you try again.`,
    unsure: (mac: string) =>
      `Could not confirm the stop for ${mac}. Check its state before you try again.`,
  },
};

export type SyncTexts = typeof sync;
