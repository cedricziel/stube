import type { Occurrence } from "./month.ts";

/**
 * All words about birthdays. The name in the answer of the server is for assistants and other
 * clients, so the page never shows it.
 */
export const BIRTHDAYS = "Birthdays";
export const OPEN_CONTACT = "Open contact";
const BIRTHDAY = "Birthday";
const turns = (age: number) => `turns ${String(age)}`;

/** What a birthday says in place of a time. */
export const birthdayWords = ({ birthday }: Occurrence) =>
  birthday?.age == null ? BIRTHDAY : `${BIRTHDAY}, ${turns(birthday.age)}`;
