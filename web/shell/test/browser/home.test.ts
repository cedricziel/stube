import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { loadUiTexts } from "@stube/ui";
import App from "../../src/App.svelte";
import { inLanguage } from "../../src/boot/names.ts";
import type { Manifest } from "../../src/boot/types.ts";
import { loadTexts } from "../../src/texts/index.ts";
import "@stube/tokens/tokens.css";
import {
  filesFixture,
  manifestFixture,
  sessionFixture,
  shellFixture,
} from "../fixtures.ts";

const files = filesFixture();
const app = (id: string, name: string) => ({
  ...files,
  id,
  surface: { ...files.surface, nav: { name, icon: "folder" } },
});
const manifest: Manifest = {
  ...manifestFixture,
  modules: [app("files", "Files"), app("photos", "Photos")],
};

let view: ReturnType<typeof mount> | undefined;
let start = "";
beforeEach(() => {
  start = location.href;
  history.replaceState(null, "");
});
afterEach(async () => {
  vi.useRealTimers();
  if (view) await unmount(view);
  view = undefined;
  await loadTexts("en");
  document.body.replaceChildren();
  history.replaceState(null, "", start);
  await page.viewport(1280, 800);
});

async function show(width: number, locale = "en") {
  await page.viewport(width, 800);
  await loadTexts(locale);
  const booted = inLanguage(manifest, locale);
  const { shell } = shellFixture(
    () => Promise.resolve(Response.json({ items: [], unread_count: 0 })),
    {
      manifest: booted,
      compact: width < 720,
      session: { ...sessionFixture, language: locale },
    },
  );
  view = mount(App, {
    target: document.body,
    props: {
      booted: {
        manifest: booted,
        session: {
          account_id: "a",
          household_id: "h",
          display_name: "Ada",
          language: locale,
          role: "owner",
          scopes: [],
          csrf_token: "c",
          admin: null,
          idle_expires_at: "2027-01-01T00:00:00Z",
        },
      },
      shell,
      desktop: await shell.loadDesktop(),
      uiTexts: await loadUiTexts(locale),
      apple: false,
      loaderOptions: {
        contract: "1.0.0",
        svelte: "5",
        manifestSvelte: "5",
        importModule: () =>
          Promise.resolve({
            mount: (target: HTMLElement) => {
              target.textContent = "App content";
              return { unmount: () => undefined };
            },
          }),
        sharedStyles: () => [],
      },
    },
  });
  flushSync();
  return shell;
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 100));
const home = () => document.querySelector<HTMLElement>("[data-home]");
const heading = () => document.querySelector("[data-home-heading]");
const tiles = () =>
  [...(home()?.querySelectorAll("li button") ?? [])].map((b) =>
    b.textContent.trim(),
  );
const click = async (name: string) => {
  // A tile on Home and the dock's button for the app have the same name.
  const tile = [...(home()?.querySelectorAll("li button") ?? [])].find(
    (b) => b.textContent.trim() === name,
  );
  await userEvent.click(
    tile ?? page.getByRole("button", { name, exact: true }),
  );
  await settled();
};
const bar = () => [
  ...document.querySelectorAll<HTMLButtonElement>(
    ".bottom-bar button[aria-label]",
  ),
];
const shown = () =>
  [...document.querySelectorAll<HTMLElement>("[data-window]")].filter(
    (w) => !w.hidden,
  );

describe("Home", () => {
  it("a_fresh_desktop_is_home", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 29, 19, 0));
    await show(1280);

    expect(heading()?.textContent).toBe("Good evening, Ada");
    expect(home()?.textContent).toContain("Tuesday, December 29");
    expect(home()?.textContent).toContain("Ziel");
    expect(tiles()).toEqual(["Files", "Photos", "Settings"]);

    await click("Files");
    expect(shown()).toHaveLength(1);
    expect(home()).toBeNull();
  });

  it("the_tiles_keep_to_the_start_with_one_gap", async () => {
    await show(1440);
    const boxes = [...(home()?.querySelectorAll("li") ?? [])].map((li) =>
      li.getBoundingClientRect(),
    );
    expect(boxes[0]?.left).toBe(heading()?.getBoundingClientRect().left);
    const gaps = boxes
      .slice(1)
      .map((box, i) => Math.round(box.left - (boxes[i]?.right ?? 0)));
    expect(new Set(gaps).size).toBe(1);
  });

  it("all_windows_minimised_is_home_and_the_last_close_focuses_its_heading", async () => {
    const shell = await show(1280);
    await click("Files");
    const [first] = shell.windows.entries();
    shell.windows.minimise(first?.id ?? "");
    await settled();
    expect(home()).not.toBeNull();
    expect(document.activeElement).toBe(heading());

    shell.windows.focus(first?.id ?? "");
    await settled();
    expect(home()).toBeNull();
    await shell.windows.close(first?.id ?? "");
    await settled();
    expect(document.activeElement).toBe(heading());
  });

  it("home_sets_the_window_aside", async () => {
    const shell = await show(390);
    await click("Files");
    expect(home()).toBeNull();

    await click("Home");
    expect(home()).not.toBeNull();
    expect(shown()).toHaveLength(0);
    expect(shell.windows.entries()).toHaveLength(1);
    expect(bar()[0]?.getAttribute("aria-current")).toBe("true");

    await click("Open apps");
    await userEvent.click(page.getByRole("menuitem", { name: "Files" }));
    await settled();
    expect(shown()).toHaveLength(1);
    expect(home()).toBeNull();
    expect(bar()[0]?.hasAttribute("aria-current")).toBe(false);
  });

  it("back_past_the_first_app_is_home", async () => {
    const shell = await show(390);
    await click("Files");

    history.back();
    await settled();

    expect(home()).not.toBeNull();
    expect(shell.windows.entries()).toHaveLength(1);
    expect(location.pathname).toBe("/");

    history.forward();
    await settled();
    expect(home()).toBeNull();
  });

  it("a_window_set_aside_returns_at_desktop_width", async () => {
    await show(390);
    await click("Files");
    await click("Home");

    await page.viewport(1280, 800);
    await settled();

    expect(shown()).toHaveLength(1);
    expect(home()).toBeNull();
  });

  it.each(["en", "de"])(
    "six_controls_fit_one_row_at_360 (%s)",
    async (locale) => {
      const shell = await show(360, locale);
      shell.windows.open(manifest.modules[0] ?? files);
      shell.progress.report("other", "copy", {
        label: "Copying",
        done: 1,
        total: null,
      });
      await settled();

      expect(bar()).toHaveLength(6);
      expect(
        new Set(bar().map((b) => b.getBoundingClientRect().top)).size,
      ).toBe(1);
    },
  );

  it.each([1440, 390, 360])(
    "a_german_app_name_keeps_to_one_line_at_%ipx",
    async (width) => {
      await show(width, "de");
      const name = [...(home()?.querySelectorAll("li .name") ?? [])].find(
        (n) => n.textContent === "Einstellungen",
      );
      const line = parseFloat(
        getComputedStyle(name ?? document.body).lineHeight,
      );
      const range = document.createRange();
      range.selectNodeContents(name ?? document.body);
      console.log(
        "NAME",
        width,
        range.getBoundingClientRect().width,
        name?.getBoundingClientRect().width,
        name?.closest("li")?.getBoundingClientRect().width,
        getComputedStyle(name ?? document.body).fontSize,
        line,
        name?.getBoundingClientRect().height,
      );
      expect(name?.getBoundingClientRect().height).toBeLessThanOrEqual(line);
    },
  );

  it("a_long_household_name_stays_on_a_narrow_screen", async () => {
    const { household } = manifest;
    manifest.household = { ...household, name: "Wohngemeinschaft".repeat(6) };
    try {
      await show(320);
      expect(home()?.scrollWidth).toBeLessThanOrEqual(320);
      expect(home()?.textContent).toContain("Wohngemeinschaft".repeat(6));
    } finally {
      manifest.household = household;
    }
  });
});
