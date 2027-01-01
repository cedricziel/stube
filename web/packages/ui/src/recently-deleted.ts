import type { ProblemError } from "@stube/sdk";

/** What a list of deleted or replaced things needs to show a row. */
export interface RecentlyDeletedRow {
  readonly id: string;
  readonly name: string;
}

/** One page of what can come back. */
export interface RecentlyDeletedPage<T extends RecentlyDeletedRow> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
}

/** Everything the dialog says that names the collection or a row. */
export interface RecentlyDeletedTexts {
  readonly title: string;
  readonly description: string;
  readonly none: string;
  readonly loadFailed: string;
  readonly tooLate: (name: string) => string;
  readonly full: string;
  readonly unreadable: (name: string) => string;
  readonly signedOut: string;
  readonly unknown: string;
  readonly question: (name: string) => string;
  readonly replaces: string;
  readonly confirm: string;
}

/** How a list of deleted things ended. */
export type RecentlyDeletedOutcome =
  | { result: "closed" }
  | { result: "restored" }
  | { result: "gone" }
  | { result: "denied"; problem: ProblemError };
