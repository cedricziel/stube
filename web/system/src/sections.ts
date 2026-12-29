import type { ModuleContext } from "@stube/sdk";
import type { IconName } from "@stube/ui";
import type { Component } from "svelte";

/** A section of a system app, shown next to the others in its navigation. */
export interface Section {
  /** Module-relative route. */
  readonly path: string;
  readonly label: string;
  /** The heading it is listed under; consecutive sections share one. */
  readonly group?: string;
  readonly icon?: IconName;
  readonly view: Component<{ ctx: ModuleContext }>;
  /** The household roles that see the section; every role when absent. */
  readonly roles?: readonly string[];
}

/** A system app's sections; the first one opens by default, unless the app names another. */
export type Sections = readonly [Section, ...Section[]];

/** The sections `role` may see; the first section must be open to every role. */
export const visibleTo = (sections: Sections, role: string): Sections =>
  [
    sections[0],
    ...sections.slice(1).filter((s) => !s.roles || s.roles.includes(role)),
  ] as const;

/** The section a route shows: its first segment, else `home`, else the first section. */
export function sectionAt(
  sections: Sections,
  path: string,
  home?: string,
): Section {
  const first = `/${path.split("/")[1] ?? ""}`;
  return (
    sections.find((s) => s.path === first) ??
    sections.find((s) => s.path === home) ??
    sections[0]
  );
}
