import type { Sections } from "../sections.ts";
import Appearance from "./Appearance.svelte";
import Access from "./Access.svelte";
import Households from "./Households.svelte";
import Language from "./Language.svelte";
import MyData from "./MyData.svelte";
import Profile from "./Profile.svelte";
import Security from "./security/Security.svelte";
import Sessions from "./Sessions.svelte";
import Storage from "./Storage.svelte";

export const SECTIONS: Sections = [
  {
    path: "/profile",
    label: "Profile",
    group: "You",
    icon: "user",
    view: Profile,
  },
  {
    path: "/security",
    label: "Security",
    group: "You",
    icon: "lock",
    view: Security,
  },
  {
    path: "/sessions",
    label: "Sessions and devices",
    group: "You",
    icon: "list",
    view: Sessions,
  },
  {
    path: "/app-passwords",
    label: "App passwords and tokens",
    group: "You",
    icon: "key",
    view: Access,
  },
  {
    path: "/households",
    label: "Households",
    group: "This home",
    icon: "household",
    view: Households,
  },
  {
    path: "/storage",
    label: "Storage",
    group: "This home",
    icon: "archive",
    view: Storage,
  },
  {
    path: "/appearance",
    label: "Appearance",
    group: "Stube",
    icon: "settings",
    view: Appearance,
  },
  {
    path: "/language",
    label: "Language",
    group: "Stube",
    icon: "language",
    view: Language,
  },
  {
    path: "/data",
    label: "My data",
    group: "Stube",
    icon: "download",
    view: MyData,
  },
];
