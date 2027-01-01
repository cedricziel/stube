import type { Sections } from "../sections.ts";
import { adminTexts } from "../texts/admin/index.ts";
import Apps from "./Apps.svelte";
import Invitations from "./Invitations.svelte";
import HouseholdData from "./HouseholdData.svelte";
import Members from "./Members.svelte";
import Modules from "./Modules.svelte";
import BackupsPage from "./BackupsPage.svelte";
import Search from "./Search.svelte";
import SignIn from "./SignIn.svelte";
import Storage from "./Storage.svelte";

/**
 * The sections, named in the language of the page. The backups and the modules are only for
 * who runs the server, so nobody else is listed an empty page.
 */
export function adminSections(instanceAdmin: boolean): Sections {
  const { groups, sections } = adminTexts().admin;
  // What an admin looks at most comes first; a wide window still opens on the backups.
  const backups = {
    path: "/overview",
    label: sections.backups,
    group: groups.safe,
    icon: "restore",
    view: BackupsPage,
  } as const;
  const modules = {
    path: "/modules",
    label: sections.modules,
    group: groups.setup,
    icon: "download",
    view: Modules,
  } as const;
  return [
    {
      path: "/members",
      label: sections.members,
      group: groups.people,
      icon: "user",
      view: Members,
    },
    {
      path: "/invitations",
      label: sections.invitations,
      group: groups.people,
      icon: "link",
      view: Invitations,
    },
    ...(instanceAdmin ? [backups] : []),
    {
      path: "/storage",
      label: sections.storage,
      group: groups.safe,
      icon: "archive",
      view: Storage,
    },
    {
      path: "/data",
      label: sections.data,
      group: groups.safe,
      icon: "download",
      view: HouseholdData,
      roles: ["owner"],
    },
    {
      path: "/apps",
      label: sections.apps,
      group: groups.setup,
      icon: "grid",
      view: Apps,
    },
    ...(instanceAdmin ? [modules] : []),
    {
      path: "/search",
      label: sections.search,
      group: groups.setup,
      icon: "search",
      view: Search,
    },
    {
      path: "/sign-in",
      label: sections.signIn,
      group: groups.setup,
      icon: "key",
      view: SignIn,
    },
  ];
}
