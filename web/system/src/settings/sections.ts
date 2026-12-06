import type { Sections } from "../sections.ts";
import Appearance from "./Appearance.svelte";
import Profile from "./Profile.svelte";
import Security from "./security/Security.svelte";
import Sessions from "./Sessions.svelte";

export const SECTIONS: Sections = [
  { path: "/profile", label: "Profile", view: Profile },
  { path: "/security", label: "Security", view: Security },
  { path: "/sessions", label: "Sessions and devices", view: Sessions },
  { path: "/appearance", label: "Appearance", view: Appearance },
];
