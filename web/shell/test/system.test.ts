import { CONTRACT_VERSION } from "@stube/sdk";
import { describe, expect, it } from "vitest";
import { satisfiesContract } from "../src/loader/loader.ts";
import { systemModule, SYSTEM_MODULES } from "../src/system.ts";

describe("system apps", () => {
  it("settings_opens_as_a_single_window_module", () => {
    const module = systemModule({
      id: "system:settings",
      name: "Settings",
      icon: "settings",
    });
    expect(module?.id).toBe("system:settings");
    expect(module?.surface.nav).toEqual({ name: "Settings", icon: "settings" });
    expect(module?.bundle?.windows.multi).toBe(false);
    expect(
      module?.bundle &&
        satisfiesContract(module.bundle.contract, CONTRACT_VERSION),
    ).toBe(true);
  });

  it("app_without_chunk_has_no_module", () => {
    expect(
      systemModule({ id: "system:search", name: "Search", icon: "search" }),
    ).toBeNull();
  });

  it("modules_cover_every_app_with_a_chunk", () => {
    // Deep links open unlisted apps too, so a member's Admin link shows why it is refused.
    expect(SYSTEM_MODULES.map((m) => m.id)).toEqual([
      "system:settings",
      "system:admin",
    ]);
  });
});
