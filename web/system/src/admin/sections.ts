import type { Section } from "../sections.ts";
import Invitations from "./Invitations.svelte";
import Members from "./Members.svelte";
import Overview from "./Overview.svelte";

export const SECTIONS: readonly [Section, ...Section[]] = [
  { path: "/overview", label: "Overview", view: Overview },
  { path: "/members", label: "Members", view: Members },
  { path: "/invitations", label: "Invitations", view: Invitations },
];
