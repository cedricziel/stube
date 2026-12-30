import type { Schemas } from "./api.ts";
import { texts } from "./texts/index.ts";

/** One contact of the file that the report names, and the line on which it begins. */
export type Note = Schemas["ContactImportNote"];
/** What an import did, or would do. The lists have at most 200 entries. */
export type Report = Schemas["ContactImport"];

/** The most bytes that the server reads. */
export const LARGEST = 64 * 1024 * 1024;

/** Why the report names a contact. */
export function reasonOf({ reason }: Note) {
  const { reasons, otherReason } = texts().import;
  const known: Partial<Record<string, string>> = reasons;
  return known[reason] ?? otherReason;
}

/** What to say for an answer that refuses the file for this address book. */
export const refusals = (book: string): Partial<Record<number, string>> =>
  texts().import.refusals(book);
