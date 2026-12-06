import { CONTRACT_VERSION } from "@stube/sdk";
import { describe, expect, it } from "vitest";
import { satisfiesContract } from "../src/loader/loader.ts";
import { systemModule } from "../src/system.ts";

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
});
