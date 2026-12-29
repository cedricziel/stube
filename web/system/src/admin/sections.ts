import type { Sections } from "../sections.ts";
import { adminTexts } from "../texts/admin/index.ts";
import Apps from "./Apps.svelte";
import Invitations from "./Invitations.svelte";
import HouseholdData from "./HouseholdData.svelte";
import Members from "./Members.svelte";
import Overview from "./Overview.svelte";
import Search from "./Search.svelte";
import SignIn from "./SignIn.svelte";
import Storage from "./Storage.svelte";

/** The sections, named in the language of the page. */
export function adminSections(): Sections {
  const { sections } = adminTexts().admin;
  return [
    { path: "/overview", label: sections.overview, view: Overview },
    { path: "/members", label: sections.members, view: Members },
    { path: "/invitations", label: sections.invitations, view: Invitations },
    { path: "/apps", label: sections.apps, view: Apps },
    { path: "/storage", label: sections.storage, view: Storage },
    { path: "/search", label: sections.search, view: Search },
    { path: "/sign-in", label: sections.signIn, view: SignIn },
    {
      path: "/data",
      label: sections.data,
      view: HouseholdData,
      roles: ["owner"],
    },
  ];
}
