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

const nothing = () =>
  Promise.resolve(Response.json({ items: [], unread_count: 0 }));

async function show(
  width: number,
  locale = "en",
  answer: (url: URL) => Promise<Response> | undefined = () => undefined,
  modules = manifest.modules,
) {
  await page.viewport(width, 800);
  await loadTexts(locale);
  const booted = inLanguage({ ...manifest, modules }, locale);
  const { shell } = shellFixture(
    (input) => {
      const url = new URL(input, location.origin);
      return answer(url) ?? nothing();
    },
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

const hit = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:files:file:0000000${String(n)}-0000-7000-8000-000000000000`,
  type: "files/file",
  title: `Letter ${String(n)}`,
  icon: "file-pdf",
  subtitle: "Home \u203a Paperwork",
  updated_at: new Date(Date.now() - n * 3_600_000).toISOString(),
  deep_link: `/app/files/file/${String(n)}`,
  snippet: "",
  ...extra,
});
/** Answers the two reads of the recent files, with the session in household `current`. */
function files_of(
  items: unknown[],
  current = () => "h",
  asked: URL[] = [],
): (url: URL) => Promise<Response> | undefined {
  return (url) => {
    if (url.pathname === "/api/v1/me/households")
      return Promise.resolve(
        Response.json({
          items: [{ id: current(), name: "Ziel", current: true }],
        }),
      );
    if (url.pathname !== "/api/v1/search") return undefined;
    asked.push(url);
    return Promise.resolve(Response.json({ items, next_cursor: null }));
  };
}
const rows = () => [
  ...(home()?.querySelectorAll<HTMLButtonElement>("[data-recent] button") ??
    []),
];
const loaded = async () => {
  await vi.waitFor(() => {
    expect(rows().length).toBeGreaterThan(0);
  });
};

describe("Home: recently changed files", () => {
  it("recent_files_open_their_file", async () => {
    const asked: URL[] = [];
    const items = [1, 2, 3, 4].map((n) => hit(n));
    const shell = await show(1280, "en", files_of(items, undefined, asked));
    const open = vi.spyOn(shell.objects, "open").mockResolvedValue();
    await loaded();

    expect(asked[0]?.searchParams.get("type")).toBe("files/file");
    expect(asked[0]?.searchParams.get("facet.origin")).toBe("managed");
    expect(asked[0]?.searchParams.getAll("facet.media")).toEqual([
      "application",
      "text",
    ]);
    expect(asked[0]?.searchParams.get("limit")).toBe("4");
    expect(asked[0]?.searchParams.has("query")).toBe(false);
    expect(home()?.textContent).toContain("Pick up where you left off");
    expect(rows()).toHaveLength(4);
    expect(rows()[1]?.textContent.replaceAll(/\s+/g, " ")).toContain(
      "Letter 2 Changed 2 h ago \u00b7 Paperwork",
    );

    rows()[0]?.click();
    expect(open).toHaveBeenCalledWith(hit(1).id);
  });

  it("an_unreadable_list_hides_the_part", async () => {
    let asked = 0;
    await show(1280, "en", (url) => {
      if (url.pathname !== "/api/v1/search") return undefined;
      asked += 1;
      return Promise.resolve(
        Response.json(
          { type: "urn:stube:problem:forbidden", status: 403 },
          {
            status: 403,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );
    });
    await vi.waitFor(() => {
      expect(asked).toBeGreaterThan(0);
    });
    await settled();

    expect(home()?.querySelector("[data-recent]")).toBeNull();
    expect(tiles()).toContain("Files");
  });

  it("a_household_switch_drops_late_files", async () => {
    let answered = false;
    const late = files_of([hit(1)], () => "another");
    await show(1280, "en", (url) => {
      if (url.pathname === "/api/v1/me/households") answered = true;
      return late(url);
    });
    await vi.waitFor(() => {
      expect(answered).toBe(true);
    });
    await settled();

    expect(home()?.textContent).not.toContain("Letter 1");
  });

  it("nothing_is_read_without_the_files_app", async () => {
    const asked: URL[] = [];
    await show(1280, "en", files_of([hit(1)], undefined, asked), [
      app("photos", "Photos"),
    ]);
    await settled();

    expect(asked).toHaveLength(0);
    expect(home()?.querySelector("[data-recent]")).toBeNull();
  });

  it("the_list_is_read_again_when_the_page_comes_back", async () => {
    let items = [hit(1)];
    await show(1280, "en", (url) => files_of(items)(url));
    await loaded();

    items = [hit(2)];
    document.dispatchEvent(new Event("visibilitychange"));

    await vi.waitFor(() => {
      expect(rows()[0]?.textContent).toContain("Letter 2");
    });
  });

  it("a_long_file_name_stays_on_a_narrow_screen", async () => {
    const title = "Versicherungsbescheinigung".repeat(5);
    await show(320, "de", files_of([hit(1, { title })]));
    await loaded();

    expect(home()?.scrollWidth).toBeLessThanOrEqual(320);
    expect(rows()[0]?.textContent).toContain(title);
    expect(rows()[0]?.textContent).toContain("Geändert vor 1 Std.");
  });

  it("the_part_starts_at_the_greetings_edge_and_does_not_move_the_tiles", async () => {
    await show(1440, "en", files_of([hit(1)]));
    const before = home()?.querySelector("li")?.getBoundingClientRect().top;
    await loaded();

    const part = home()
      ?.querySelector("[data-recent]")
      ?.getBoundingClientRect();
    expect(part?.left).toBe(heading()?.getBoundingClientRect().left);
    expect(part?.width).toBeLessThanOrEqual(512);
    expect(home()?.querySelector("li")?.getBoundingClientRect().top).toBe(
      before,
    );
  });
});
