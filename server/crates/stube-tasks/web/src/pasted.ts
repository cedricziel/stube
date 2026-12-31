import { texts } from "./texts/index.ts";

const MARKS = /^(?:\s*(?:[-*•]|\[[ xX]?\]))*\s*/;

/** The text of each line that has some, without the marks of a list. */
export function pastedItems(text: string): string[] {
  return text
    .split(/\r\n|\r|\n/)
    .map((line) => line.replace(MARKS, "").trim())
    .filter((line) => line !== "");
}

/** Why these items cannot be added together, if they cannot. */
export function refusal(items: string[]): string | undefined {
  const { tooMany, tooLong } = texts().task;
  if (items.length > 100) return tooMany(items.length);
  const long = items.find((item) => Array.from(item).length > 200);
  return long === undefined
    ? undefined
    : tooLong(items.indexOf(long) + 1, Array.from(long).slice(0, 40).join(""));
}
