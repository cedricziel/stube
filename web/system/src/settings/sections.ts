import type { ModuleContext } from "@stube/sdk";
import type { Component } from "svelte";
import Profile from "./Profile.svelte";
import Sessions from "./Sessions.svelte";

export interface Section {
  /** Module-relative route. */
  readonly path: string;
  readonly label: string;
  readonly view: Component<{ ctx: ModuleContext }>;
}

const PROFILE: Section = { path: "/profile", label: "Profile", view: Profile };

export const SECTIONS: readonly Section[] = [
  PROFILE,
  { path: "/sessions", label: "Sessions and devices", view: Sessions },
];

/** The section a route shows: its first segment, or Profile. */
export function sectionAt(path: string): Section {
  const first = `/${path.split("/")[1] ?? ""}`;
  return SECTIONS.find((s) => s.path === first) ?? PROFILE;
}
