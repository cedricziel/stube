/** Copying a folder to a place of the person's choice, in English. */
export const exporting = {
  title: (folder: string) => `Export ${folder}`,
  about:
    "Choose a private location outside synced folders. Files makes a new folder and checks each saved copy against Stube.",
  what: "This copies current files you can access, including hidden files and folders. It skips external items, trash and pending uploads.",
  choose: "Choose destination",
  copying: "Copying and verifying files",
  /** The path of one file follows. */
  now: "Copying and verifying…",
  partial: "Stopping leaves a partial copy.",
  stop: "Stop",
  close: "Close",
  failed:
    "Could not finish the export. Check folder permissions and free space, then try again.",
  verified: (count: number) =>
    `${String(count)} ${count === 1 ? "file" : "files"} verified`,
  destination: (folder: string) => `Destination: ${folder}`,
  check: "Check these items before relying on this copy.",
  /** What the person has to check afterwards. */
  issues: {
    /** `path` is empty for the exported folder itself. */
    unlisted: (path: string) =>
      `${path || "Selected folder"}: could not list folder`,
    external: (path: string) => `${path}: external item`,
    renamed: (path: string, name: string) =>
      `${path}: name conflict, using ${name}`,
    noChecksum: (path: string) => `${path}: no checksum`,
    mismatch: (path: string) => `${path}: checksum mismatch`,
    unverified: (path: string) => `${path}: could not verify`,
    notCopied: (path: string) => `${path}: could not copy`,
    changesUnknown: "Could not check for changes during export.",
    changed: "Space changed during export. Check for edits and export again.",
  },
};

export type ExportTexts = typeof exporting;
