import type { ModuleContext } from "@stube/sdk";
import type { Component } from "svelte";

/** A section of a system app, shown next to the others in its navigation. */
export interface Section {
  /** Module-relative route. */
  readonly path: string;
  readonly label: string;
  readonly view: Component<{ ctx: ModuleContext }>;
}

/** The section a route shows: its first segment, or the first section. */
export function sectionAt<S extends Section>(
  sections: readonly [S, ...S[]],
  path: string,
): S {
  const first = `/${path.split("/")[1] ?? ""}`;
  return sections.find((s) => s.path === first) ?? sections[0];
}
