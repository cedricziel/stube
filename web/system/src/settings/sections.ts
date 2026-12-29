import type { Sections } from "../sections.ts";
import { texts } from "../texts/index.ts";
import Appearance from "./Appearance.svelte";
import Access from "./Access.svelte";
import Households from "./Households.svelte";
import Language from "./Language.svelte";
import MyData from "./MyData.svelte";
import Profile from "./Profile.svelte";
import Security from "./security/Security.svelte";
import Sessions from "./Sessions.svelte";
import Storage from "./Storage.svelte";

/** The sections, named in the language of the page. */
export function settingsSections(): Sections {
  const { groups, sections } = texts().settings;
  return [
    {
      path: "/profile",
      label: sections.profile,
      group: groups.you,
      icon: "user",
      view: Profile,
    },
    {
      path: "/security",
      label: sections.security,
      group: groups.you,
      icon: "lock",
      view: Security,
    },
    {
      path: "/sessions",
      label: sections.sessions,
      group: groups.you,
      icon: "list",
      view: Sessions,
    },
    {
      path: "/app-passwords",
      label: sections.access,
      group: groups.you,
      icon: "key",
      view: Access,
    },
    {
      path: "/households",
      label: sections.households,
      group: groups.home,
      icon: "household",
      view: Households,
    },
    {
      path: "/storage",
      label: sections.storage,
      group: groups.home,
      icon: "archive",
      view: Storage,
    },
    {
      path: "/appearance",
      label: sections.appearance,
      group: groups.stube,
      icon: "settings",
      view: Appearance,
    },
    {
      path: "/language",
      label: sections.language,
      group: groups.stube,
      icon: "language",
      view: Language,
    },
    {
      path: "/data",
      label: sections.data,
      group: groups.stube,
      icon: "download",
      view: MyData,
    },
  ];
}
