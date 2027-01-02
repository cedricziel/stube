/** A number in a line whose room is kept before it is known. */
export const upToNine = (count: number): string =>
  count > 9 ? "9+" : String(count);
