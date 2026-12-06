import type { Section } from "../sections.ts";
import Profile from "./Profile.svelte";
import Sessions from "./Sessions.svelte";

export const SECTIONS: readonly [Section, ...Section[]] = [
  { path: "/profile", label: "Profile", view: Profile },
  { path: "/sessions", label: "Sessions and devices", view: Sessions },
];
