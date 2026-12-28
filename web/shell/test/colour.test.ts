import { readFileSync } from "node:fs";
import { tokens } from "@stube/tokens";
import { describe, expect, it } from "vitest";
import { appColour } from "../src/apps/colour.ts";

/** Every app the shell knows; Settings and Admin are one and the same to a person. */
const KNOWN = [
  "files",
  "photos",
  "music",
  "tasks",
  "calendar",
  "contacts",
  "notes",
  "search",
  "settings",
];

describe("appColour", () => {
  it.each(["light", "dark"] as const)(
    "gives no two known apps the same colour (%s)",
    (theme) => {
      const fills = KNOWN.map((app) => tokens[theme][`app-${appColour(app)}`]);
      expect(fills.every(Boolean)).toBe(true);
      expect(new Set(fills).size).toBe(KNOWN.length);
      expect(appColour("admin")).toBe(appColour("settings"));
    },
  );

  it("has a tile rule for every known app", () => {
    const tile = readFileSync(
      new URL("../src/apps/AppTile.svelte", import.meta.url),
      "utf8",
    );
    for (const app of KNOWN) {
      expect(tile).toContain(`var(--app-${appColour(app)})`);
    }
  });

  it("keeps a spare colour for an app it does not know", () => {
    expect(appColour("recipes")).toBe("music");
    expect(appColour("system:recipes")).toBe("music");
  });
});
