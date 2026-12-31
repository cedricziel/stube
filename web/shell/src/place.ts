import type { components } from "@stube/sdk/openapi";
import { texts } from "./texts/index.ts";

const MARK = " › ";

type Placed = Pick<
  components["schemas"]["SearchItem"],
  "subtitle" | "in_own_space"
>;

/** The second line of a search result, with the person's own space named in their language. */
export function placeOf(item: Placed): string | undefined {
  if (!item.in_own_space || !item.subtitle) return item.subtitle ?? undefined;
  const [, ...below] = item.subtitle.split(MARK);
  return [texts().common.ownFiles, ...below].join(MARK);
}

/** The folder a file lies in: the last part of its path. */
export const folderOf = (item: Placed): string | undefined =>
  placeOf(item)?.split(MARK).at(-1);
