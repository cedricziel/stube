import type { ModuleContext } from "@stube/sdk";
import type { Component } from "svelte";

/** A section of a system app, shown next to the others in its navigation. */
export interface Section {
  /** Module-relative route. */
  readonly path: string;
  readonly label: string;
  readonly view: Component<{ ctx: ModuleContext }>;
}

/** A system app's sections; the first one opens by default. */
export type Sections = readonly [Section, ...Section[]];

/** The section a route shows: its first segment, or the first section. */
export function sectionAt(sections: Sections, path: string): Section {
  const first = `/${path.split("/")[1] ?? ""}`;
  return sections.find((s) => s.path === first) ?? sections[0];
}
