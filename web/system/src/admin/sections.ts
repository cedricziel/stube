import type { Sections } from "../sections.ts";
import Apps from "./Apps.svelte";
import Invitations from "./Invitations.svelte";
import HouseholdData from "./HouseholdData.svelte";
import Members from "./Members.svelte";
import Overview from "./Overview.svelte";
import Search from "./Search.svelte";
import SignIn from "./SignIn.svelte";
import Storage from "./Storage.svelte";

export const SECTIONS: Sections = [
  { path: "/overview", label: "Overview", view: Overview },
  { path: "/members", label: "Members", view: Members },
  { path: "/invitations", label: "Invitations", view: Invitations },
  { path: "/apps", label: "Apps", view: Apps },
  { path: "/storage", label: "Storage", view: Storage },
  { path: "/search", label: "Search", view: Search },
  { path: "/sign-in", label: "Sign-in", view: SignIn },
  {
    path: "/data",
    label: "Household data",
    view: HouseholdData,
    roles: ["owner"],
  },
];
