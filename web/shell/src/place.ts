import type { components } from "@stube/sdk/openapi";
import { texts } from "./texts/index.ts";

const MARK = " › ";

type Placed = Pick<
  components["schemas"]["SearchItem"],
  "subtitle" | "in_own_space" | "shared_space"
>;

/** The title of a search result; the whole space of somebody else is named after them. */
export const titleOf = (
  item: Pick<Placed, "shared_space"> & { readonly title: string },
): string =>
  item.shared_space?.itself
    ? texts().common.filesOf(item.shared_space.owner_name)
    : item.title;

/** The second line of a search result, with the space it starts in named in their language. */
export function placeOf(item: Placed): string | undefined {
  const { shared_space: shared, subtitle } = item;
  if (shared && !shared.itself) {
    const { owner_name: owner, folders } = shared;
    const space =
      owner && folders.length > 0 ? owner : texts().common.filesOf(owner);
    return [space, ...folders].join(MARK);
  }
  if (!item.in_own_space || !subtitle) return subtitle ?? undefined;
  const [, ...below] = subtitle.split(MARK);
  return [texts().common.ownFiles, ...below].join(MARK);
}

/** The folder a file lies in: the last part of its path. */
export const folderOf = (item: Placed): string | undefined =>
  item.shared_space
    ? (item.shared_space.folders.at(-1) ?? placeOf(item))
    : placeOf(item)?.split(MARK).at(-1);
