import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { launcherApps } from "../../src/launcher/apps.ts";
import Launcher from "../../src/launcher/Launcher.svelte";
import { manifestFixture } from "../fixtures.ts";

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
});

function showLauncher() {
  const onopen = vi.fn();
  const props = {
    open: true,
    apps: launcherApps({
      ...manifestFixture,
      system_apps: ["search", "settings"],
    }),
    onopen,
  };
  views.push(mount(Launcher, { target: document.body, props }));
  flushSync();
  return { onopen };
}

describe("launcher", () => {
  it("enter_opens_the_first_match", async () => {
    const { onopen } = showLauncher();
    await userEvent.keyboard("set");
    expect(
      [...document.querySelectorAll("[role=option]")].map((o) =>
        o.textContent.trim(),
      ),
    ).toEqual(["Settings"]);
    await userEvent.keyboard("{Enter}");
    expect(onopen).toHaveBeenCalledWith(
      expect.objectContaining({ id: "system:settings" }),
    );
    expect(document.querySelector("dialog")?.open).toBe(false);
  });

  it("click_opens_an_app", async () => {
    const { onopen } = showLauncher();
    const files = document.querySelector("[role=option]");
    if (!files) throw new Error("no option");
    await userEvent.click(files);
    expect(onopen).toHaveBeenCalledWith(
      expect.objectContaining({ id: "files" }),
    );
  });

  it("arrows_move_the_selection", async () => {
    const { onopen } = showLauncher();
    const input = document.querySelector<HTMLInputElement>("[role=combobox]");
    expect(document.activeElement).toBe(input);
    await userEvent.keyboard("{ArrowDown}");
    const active = input?.getAttribute("aria-activedescendant") ?? "";
    expect(document.getElementById(active)?.textContent.trim()).toBe("Search");
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    await userEvent.keyboard("{Enter}");
    expect(onopen).toHaveBeenCalledWith(
      expect.objectContaining({ id: "system:settings" }),
    );
  });

  it("escape_closes_with_a_query", async () => {
    showLauncher();
    await userEvent.keyboard("se{Escape}");
    expect(document.querySelector("dialog")?.open).toBe(false);
  });

  it("enter_confirming_ime_text_opens_nothing", () => {
    const { onopen } = showLauncher();
    document.querySelector("[role=combobox]")?.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Enter",
        isComposing: true,
        bubbles: true,
      }),
    );
    expect(onopen).not.toHaveBeenCalled();
  });

  it("says_when_nothing_matches", async () => {
    showLauncher();
    await userEvent.keyboard("zzz");
    expect(document.body.textContent).toContain("No apps match");
    expect(
      document.querySelector("[role=combobox]")?.getAttribute("aria-expanded"),
    ).toBe("false");
  });
});
