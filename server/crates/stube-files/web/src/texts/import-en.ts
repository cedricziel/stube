import type { ArchiveRefusal } from "../nextcloud-archive.ts";
import type { GapReason } from "../nextcloud.ts";

const items = (count: number, one: string, many: string) =>
  `${String(count)} ${count === 1 ? one : many}`;

/** Looking at a folder of another service, and copying it to one's own files, in English. */
export const importing = {
  title: "Preview Nextcloud folder",
  copyTitle: "Nextcloud copy",
  /** Why a ZIP was refused. */
  archive: {
    "too-large":
      "This ZIP is too large. The ZIP and its unpacked contents must each be 64 MiB or smaller. Choose a smaller folder and download it as a ZIP.",
    "too-many-items":
      "This ZIP has more than 1,000 items including folders. Choose a smaller folder and download it as a ZIP.",
    encrypted:
      "This ZIP contains encrypted entries. Make an unencrypted ZIP of one folder and try again.",
    "unsafe-path":
      "This ZIP contains an unsafe entry or path, such as a link, a backslash or “..”. Make a new ZIP of one folder and try again.",
    "ambiguous-path":
      "This ZIP has duplicate names or both a file and a folder with the same name. Make a new ZIP of one folder and try again.",
    "one-folder":
      "This ZIP must contain one top-level folder. Download that folder as a ZIP and try again.",
    unreadable:
      "Couldn’t read this ZIP. Check that it is complete and try a new ZIP of one folder.",
  } as Record<ArchiveRefusal, string>,
  unreadable: "Couldn’t read this folder. Check folder access and try again.",
  /** Why something in the folder is left out. */
  gaps: {
    "unreadable folder": "unreadable folder",
    "unsupported name or depth": "unsupported name or depth",
    "name conflict": "name conflict",
    "Nextcloud client file": "Nextcloud client file",
    "unreadable file": "unreadable file",
  } as Record<GapReason, string>,
  gap: (path: string, why: string) => `${path} — ${why}`,
  excluded: (count: number) => `Excluded (${String(count)})`,
  start: {
    zip: "Choose a Nextcloud ZIP with one folder. Only this snapshot is checked. The ZIP and its contents must each fit in 64 MiB with at most 1,000 entries.",
    folder:
      "Choose one folder synced by Nextcloud on this device. Make it available offline first. A ZIP downloaded from Nextcloud, up to 64 MiB, keeps names that a browser can’t read from a folder.",
    local:
      "Only local items count. Shares, earlier versions and unsynced items are excluded. Nothing is uploaded until you confirm.",
    chooseZip: "Choose ZIP",
    chooseFolder: "Choose folder",
    reading: "Reading local folder",
    readingNow: "Reading local folder…",
  },
  found: {
    counts: (files: number, folders: number, size: string) =>
      `${items(files, "file", "files")} · ${items(folders, "folder", "folders")} · ${size}`,
    about: "Includes the selected folder. Available space in Stube is unknown.",
    hidden:
      "The browser leaves some names out without listing them, such as desktop.ini or names with : or ?. Compare the counts with Nextcloud.",
    included: "Included items",
    copyFor: (person: string) =>
      `Copy to private Home for ${person}. Existing files stay untouched. This device saves progress until completion.`,
    inApp: "Use a private device.",
    inBrowser: "Use a private browser profile.",
    who: "Account and household",
    account: (id: string) => `Account ${id}`,
    household: (id: string) => `Household ${id}`,
    /** The name the copy gets until the person types another. */
    trial: (folder: string) => `${folder} trial`,
    name: "New folder in Home",
    badName: "Enter a valid folder name.",
    copy: "Copy to private Home",
  },
  copy: {
    home: "Home",
    kept: "This device has a saved copy in progress. Resume only if this is the same source. Forgetting progress leaves both libraries unchanged.",
    progress: (done: number, all: number, excluded: number) =>
      `${String(done)} of ${String(all)} verified · ${String(excluded)} excluded`,
    now: "Copying and verifying",
    nowLong: "Copying and verifying…",
    stopped: (why: string) => `Copy stopped. ${why}`,
    againZip:
      "Closing keeps earlier copies. Reselect the same ZIP and destination to resume.",
    againFolder:
      "Closing keeps earlier copies. Reselect the same folder and destination to resume.",
    items: "Progress by item",
    item: (path: string, state: string) => `${path} — ${state}`,
    verified: "Verified",
    checking: "Checking",
    unverified: "Unverified",
    remaining: "Remaining",
    forget: "Forget progress",
    open: "Open in Files",
    resume: "Resume copy",
    retry: "Retry copy",
  },
  stop: "Stop",
  close: "Close",
  /** Why the copy stopped. */
  problems: {
    taken: "Name taken. Close and preview with another destination.",
    busy: "Another window has used this destination. Close and preview again.",
    damaged:
      "Saved progress is damaged. Check Files and forget this record before starting again.",
    storage:
      "Allow storage in a private browser profile with enough space for progress.",
    expired:
      "The retry window expired. Check Files and choose a new destination.",
    session: "Sign back in to the original account and household.",
    changed: "The source changed or could not be read. Preview again.",
    mismatch: "Verification failed. Keep both copies and preview again.",
    other:
      "Check access, sharing and your connection. Earlier copies may now be visible.",
  },
};

export type ImportTexts = typeof importing;
