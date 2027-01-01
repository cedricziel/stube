/** The texts of the phones' backups, fetched with the line and the list that say them. */
import { photosTexts } from "./index.ts";

const phones = (count: number): string =>
  count === 1 ? "1 phone" : `${String(count)} phones`;

export const phonesEn = {
  /** For dates; `undefined` keeps the browser's own. */
  locale: undefined as string | undefined,
  title: "Phone backups",
  checkFailed: "Could not check phone backups",
  upToDate: (count: number): string => `${phones(count)} up to date`,
  behind: (behind: number, count: number): string =>
    `${String(behind)} of ${phones(count)} need${behind === 1 ? "s" : ""} a look`,
  checking: "Checking phone backups",
  none: "No phone reports yet",
  noneMeaning:
    "Open Backup in Stube Photos on your phone and choose Back up now.",
  phone: (id: string, when: string): string => `Phone ${id} · ${when}`,
  interrupted: "Scan interrupted.",
  never: "No completed scan yet.",
  stale: (when: string): string =>
    `No completed scan in 24 hours. Last completed ${when}.`,
  completed: (when: string): string => `Scan completed ${when}.`,
  counts: (
    done: number,
    failed: number,
    queued: number,
    skipped: number,
    unread: number,
  ): string =>
    `${String(done)} backed up · ${String(failed)} failed · ${String(queued)} waiting · ${String(skipped)} skipped · ${String(unread)} unread in shared albums`,
  explain:
    "Only selected, accessible media count. To review missed items or retry, open Backup on that phone.",
  refresh: "Refresh",
  close: "Close",
};

export type PhonesTexts = typeof phonesEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const phonesTexts = (): PhonesTexts => photosTexts().phones ?? phonesEn;
