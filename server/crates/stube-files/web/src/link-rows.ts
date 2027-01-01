import { type FileNode } from "./api.ts";
import { sortNodes } from "./format.ts";
import type { Kept, Listed, Order } from "./listing.ts";

/** The list a visitor opened a file from: its order, and the rows that were loaded. */
export interface Left {
  readonly order: Order;
  readonly kept: Kept | undefined;
}

/** What a visitor sees of a folder, in the order of the list. */
export function rowsOf(
  { items, whole }: Pick<Listed, "items" | "whole">,
  { sort, descending }: Order,
  collator: Intl.Collator,
): readonly FileNode[] {
  const seen = items.filter((item) => !item.name.startsWith("."));
  return whole ? sortNodes(seen, sort, descending, collator) : seen;
}
