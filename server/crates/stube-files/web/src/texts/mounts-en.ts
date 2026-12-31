const items = (count: number, shown: string): string =>
  `${shown} ${count === 1 ? "item" : "items"}`;

/**
 * Folders on the server's own disks, in English. `count` chooses between one and many, and `shown`
 * is that number as the locale writes it.
 */
export const mounts = {
  intro:
    "Folders on the server’s disks. You can open and download the files in them. Files never changes anything on the disk.",
  none: {
    title: "No folders to attach",
    about:
      "A folder on the server’s disks appears here once the server admin offers it to this household.",
  },
  attached: "Attached folders",
  ready: "Ready to attach",
  in: (place: string) => `In ${place}`,
  inLocked: "In a place you cannot open",
  /** How a folder is doing; `count` is 0 when nothing is known yet. */
  state: {
    soon: "Scan starts soon",
    scanning: (count: number, shown: string) =>
      count > 0 ? `Scanning · ${items(count, shown)} so far` : "Scanning",
    detaching: (count: number, shown: string) =>
      count > 0 ? `Detaching · ${items(count, shown)} left` : "Detaching",
    unavailable: "Not available",
    held: "Waiting for you",
    ready: (count: number, shown: string, date: string | null) =>
      `${items(count, shown)}${date === null ? "" : ` · Scanned ${date}`}`,
  },
  /** What is wrong with a folder and what to do about it. */
  advice: {
    held: (count: number, shown: string) =>
      `A scan found ${items(count, shown)} missing from the disk. They stay listed until you confirm.`,
    remove: (count: number, shown: string) => `Remove ${items(count, shown)}`,
    unfinished:
      "The last scan did not finish. New and changed files may be missing.",
    notOffered:
      "The server admin no longer offers this folder to your household. Ask them, or detach it.",
    serverFolder:
      "The server admin has to choose another folder for this. Files will not open it until then. Ask them, or detach it.",
    replaced:
      "The disk came back as a different disk. Files leaves it alone until you accept it.",
    useNew: "Use the new disk",
    empty: (count: number, shown: string) =>
      `The folder is empty now, but it held ${items(count, shown)}. Its disk is probably not connected. Connect it, then check again.`,
    unreadable:
      "The server cannot read the folder. Its disk may not answer, or the server may not be allowed to read it.",
    missing:
      "The folder is not there. Its disk may be off or not connected. Connect it, then check again.",
    back: "The folder is back. Check again to use it now.",
    check: "Check again",
  },
  /** What a scan left out; the list is joined as the locale writes one. */
  leftOut: (list: string) => `Left out: ${list}.`,
  /** One and many of each kind that a scan leaves out. */
  kinds: {
    link: ["link", "links"],
    otherDisk: ["folder on another disk", "folders on another disk"],
    name: ["unreadable name", "unreadable names"],
    deep: ["item nested too deep", "items nested too deep"],
    special: ["special file", "special files"],
  },
  reading: "Read for Photos and Music",
  readingAbout: "They look for photos and songs here in the background.",
  /** `why`: the server's words, or `null` when it gave no answer. */
  readingKept: (name: string, why: string | null) =>
    why === null
      ? `Reading ${name} was not changed. Check your connection and try again.`
      : `Reading ${name} was not changed: ${why}`,
  /** `action` is the text of the button, which a person may say to press it. */
  of: (action: string, name: string) => `${action}: ${name}`,
  scan: "Scan again",
  scanned: (name: string) => `${name} is being scanned.`,
  upToDate: (name: string) => `${name} is up to date.`,
  notReady: (name: string) => `${name} is still not available.`,
  notScanned: (name: string) => `${name} could not be scanned.`,
  /** The server's own words. */
  refused: (why: string) => why,
  detach: {
    open: "Detach…",
    /** Without the dots, for the name of the button and in the dialog. */
    detach: "Detach",
    title: (name: string) => `Detach ${name}?`,
    about:
      "The folder disappears from Files and from the apps that show its files, for everyone. Shares and links to its files stop working.",
    stays: "The files on the disk stay as they are.",
    lost: "Favourites and places in albums are lost for these files, also if you attach it again.",
    failed: (name: string, why: string | null) =>
      why === null
        ? `${name} was not detached. Check your connection and try again.`
        : `${name} was not detached: ${why}`,
  },
  empty: {
    open: "Use the empty folder…",
    use: "Use the empty folder",
    title: "Use the empty folder?",
    about:
      "Do this only if the folder is meant to be empty. If its disk is just not connected, connect it and check again instead.",
    after: (name: string) =>
      `What Files still lists from ${name} is removed from the list after a scan.`,
  },
  attach: {
    open: "Attach…",
    attach: "Attach",
    title: (name: string) => `Attach ${name}`,
    about: "Files shows the folder and never changes anything on the disk.",
    name: "Name in Files",
    choose: "Choose where the folder appears.",
    onlyYou:
      "In your Home only you see these files, unless the folder you chose is shared.",
    /** `null`: a space without a name. */
    everyone: (space: string | null) =>
      `Everyone who can open ${space ?? "this space"} sees these files.`,
    taken: (folder: string) =>
      `${folder} already has something with this name.`,
    done: (name: string) =>
      `${name} is attached. Its files appear while it is scanned.`,
  },
  /** Above the files of such a folder. */
  banner: {
    /** For a folder whose name is not known. */
    folder: "The folder",
    gone: "The disk of this folder is unavailable.",
    lastKnown: "You see its last known contents.",
  },
};

export type MountsTexts = typeof mounts;
