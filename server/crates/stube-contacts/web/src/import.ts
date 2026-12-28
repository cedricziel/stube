/** One contact of the file that the report names. */
export interface Note {
  /** The line of the file on which it begins. */
  line: number;
  name: string;
  reason: string;
}

/** What an import did, or would do. The lists have at most 200 entries. */
export interface Report {
  counts: Record<
    | "added"
    | "unchanged"
    | "kept"
    | "replaced"
    | "left_out"
    | "filled"
    | "converted",
    number
  >;
  left_out: Note[];
  filled: Note[];
  different: Note[];
}

/** The most bytes that the server reads. */
export const LARGEST = 64 * 1024 * 1024;

export const contacts = (count: number) =>
  `${String(count)} ${count === 1 ? "contact" : "contacts"}`;

export const reasons: Partial<Record<string, string>> = {
  too_large: "Larger than 1 MiB",
  too_many_lines: "Longer than 5,000 lines",
  unfinished: "A part of it is missing",
  nested: "Another contact is inside it",
  version: "Its format is unknown",
  characters: "Its letters cannot be read for certain",
  no_name: "It has no name, company, email or number",
  unreadable: "One of its lines cannot be read",
  repeated: "It is in the file more than once",
  from_name: "From the other parts of the name",
  from_company: "From the company",
  from_email: "From the email address",
  from_phone: "From the phone number",
  different: "Not the same as in Stube",
};

/** What to say for an answer that refuses the file for this address book. */
export const refusals = (book: string): Partial<Record<number, string>> => ({
  400: "This is not a contacts file, or it did not arrive completely. Choose a file that ends in .vcf.",
  404: "This address book is not there any more.",
  413: "This file is too large. Stube reads at most 64 MiB and 10,000 contacts at a time. Save your contacts in smaller parts and import each of them.",
  429: "The server is busy with other imports. Wait a moment and try again.",
  507: `${book} has room for 10,000 contacts, and this file has more than fit. Nothing was added.`,
});
