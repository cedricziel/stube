import type { Sections } from "../sections.ts";
import Profile from "./Profile.svelte";
import Sessions from "./Sessions.svelte";

export const SECTIONS: Sections = [
  { path: "/profile", label: "Profile", view: Profile },
  { path: "/sessions", label: "Sessions and devices", view: Sessions },
];
