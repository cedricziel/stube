import type { Sections } from "../sections.ts";
import Appearance from "./Appearance.svelte";
import Access from "./Access.svelte";
import Households from "./Households.svelte";
import MyData from "./MyData.svelte";
import Profile from "./Profile.svelte";
import Security from "./security/Security.svelte";
import Sessions from "./Sessions.svelte";
import Storage from "./Storage.svelte";

export const SECTIONS: Sections = [
  { path: "/profile", label: "Profile", view: Profile },
  { path: "/security", label: "Security", view: Security },
  { path: "/sessions", label: "Sessions and devices", view: Sessions },
  {
    path: "/app-passwords",
    label: "App passwords and tokens",
    view: Access,
  },
  { path: "/households", label: "Households", view: Households },
  { path: "/storage", label: "Storage", view: Storage },
  { path: "/appearance", label: "Appearance", view: Appearance },
  { path: "/data", label: "My data", view: MyData },
];
