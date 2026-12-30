import type { Occurrence } from "./month.ts";
import { texts } from "./texts/index.ts";

/** What a birthday says in place of a time. */
export const birthdayWords = ({ birthday }: Occurrence) =>
  texts().birthdays.when(birthday?.age);
