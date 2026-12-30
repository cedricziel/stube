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
  if (items.length > 100)
    return `Add at most 100 tasks at once. These are ${String(items.length)}.`;
  const long = items.find((item) => Array.from(item).length > 200);
  return long === undefined
    ? undefined
    : `Task ${String(items.indexOf(long) + 1)} has more than 200 characters: “${Array.from(long).slice(0, 40).join("")}…”`;
}
