import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { loadUiTexts } from "@stube/ui";
import App from "../../src/App.svelte";
import { inLanguage } from "../../src/boot/names.ts";
import type { Manifest } from "../../src/boot/types.ts";
import { loadTexts } from "../../src/texts/index.ts";
import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { largeText } from "../../../packages/ui/test/large-text.ts";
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
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
  document.documentElement.lang = "en";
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
  system_apps = manifest.system_apps,
) {
  await page.viewport(width, 800);
  await loadTexts(locale);
  const booted = inLanguage({ ...manifest, modules, system_apps }, locale);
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
  // Pictures that load: the card leaves out those that do not.
  vi.spyOn(shell.quietApi, "mediaUrl").mockImplementation((path) =>
    path.includes(uuid(666)) ? "data:image/gif;base64,x" : `${gif}#${path}`,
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
const uuid = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const gif =
  "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==";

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

  it.each([
    [320, 1, 3],
    [320, 1.5, 2],
    [320, 2, 2],
    [390, 2, 2],
    [1280, 2, 5],
  ])(
    "app_names_have_room_at_%s_px_and_text_times_%s",
    async (width, scale, least) => {
      await document.fonts.load('450 13px "Atkinson Hyperlegible Next"');
      document.documentElement.style.fontSize = `${String(16 * scale)}px`;
      document.documentElement.lang = "de";
      largeText(scale);
      const ids = ["contacts", "files", "music", "notes", "photos", "tasks"];
      const names = [
        "Kontakte",
        "Dateien",
        "Musik",
        "Notizen",
        "Fotos",
        "Aufgaben",
      ];
      await show(
        width,
        "de",
        undefined,
        ids.map((id, n) => app(id, names[n] ?? id)),
        ["search", "settings", "admin"],
      );
      const list = home()?.querySelector("ul");
      if (!list) throw new Error("no tiles");
      const named = [...list.querySelectorAll<HTMLElement>(".name")];
      expect(named.map((n) => n.textContent)).toEqual([
        ...names,
        "Einstellungen",
        "Verwaltung",
      ]);
      const tops = named.map((n) => n.getBoundingClientRect().top);
      expect(
        tops.filter((top) => top === tops[0]).length,
      ).toBeGreaterThanOrEqual(least);
      for (const name of named) {
        const line = parseFloat(getComputedStyle(name).lineHeight);
        const lines = Math.round(name.getBoundingClientRect().height / line);
        // Only the longest may go on, and then between its syllables.
        expect(lines, name.textContent).toBeLessThanOrEqual(
          name.textContent === "Einstellungen" ? 2 : 1,
        );
        expect(name.scrollWidth).toBeLessThanOrEqual(name.clientWidth);
      }
      expect(home()?.scrollWidth).toBe(home()?.clientWidth);
    },
  );

  it("a_household_app_opens_and_reuses_the_tables_window", async () => {
    const tables = {
      ...files,
      id: "tables",
      surface: {
        ...files.surface,
        nav: { name: "Tables", icon: "grid" },
        dynamic_apps: true,
      },
    };
    const first = `stube:tables:app:${uuid(1)}`;
    const second = `stube:tables:app:${uuid(2)}`;
    const shell = await show(
      390,
      "en",
      (url) =>
        url.pathname === "/api/tables/v1/apps"
          ? Promise.resolve(
              Response.json({
                items: [
                  { id: first, name: "Home Inventory", icon: "grid" },
                  { id: second, name: "Garden Plan", icon: "grid" },
                ],
              }),
            )
          : undefined,
      [files, tables],
    );
    const tile = (name: string): HTMLButtonElement => {
      const found = [
        ...(home()?.querySelectorAll<HTMLButtonElement>("li button") ?? []),
      ].find((button) => button.textContent.trim() === name);
      if (!found) throw new Error(`no tile ${name}`);
      return found;
    };
    const routePath = (id: string) =>
      shell.context(id, new AbortController().signal).route.path;
    await vi.waitFor(() => {
      expect(() => tile("Home Inventory")).not.toThrow();
    });
    expect(() => tile("Tables")).not.toThrow();

    await userEvent.click(tile("Home Inventory"));
    await vi.waitFor(() => {
      expect(shell.windows.entries()).toHaveLength(1);
    });
    const [entry] = shell.windows.entries();
    expect(entry?.module.id).toBe("tables");
    expect(entry ? routePath(entry.id) : null).toBe(`/app/${first}`);

    await userEvent.click(
      page.getByRole("button", { name: "Home", exact: true }),
    );
    await vi.waitFor(() => {
      expect(home()).not.toBeNull();
      expect(() => tile("Garden Plan")).not.toThrow();
    });

    await userEvent.click(tile("Garden Plan"));
    await vi.waitFor(() => {
      const focused = shell.windows.focusedEntry();
      expect(focused ? routePath(focused.id) : null).toBe(`/app/${second}`);
    });
    expect(shell.windows.entries()).toHaveLength(1);
    expect(shell.windows.focusedEntry()?.id).toBe(entry?.id);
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

  it("home_never_asks_for_access", async () => {
    let asked = 0;
    const shell = await show(1280, "en", (url) => {
      const photos = url.pathname.startsWith("/api/photos/");
      if (!photos && url.pathname !== "/api/v1/search") return undefined;
      asked += 1;
      const scope = photos ? "photos:read" : "files:read";
      return Promise.resolve(
        Response.json(
          { type: "urn:stube:problem:forbidden", status: 403 },
          {
            status: 403,
            headers: {
              "content-type": "application/problem+json",
              "www-authenticate": `Bearer error="insufficient_scope", scope="${scope}"`,
            },
          },
        ),
      );
    });
    await vi.waitFor(() => {
      expect(asked).toBeGreaterThan(1);
    });
    await settled();

    expect(shell.reauthRequest()).toBeNull();
    expect(tiles()).toEqual(["Files", "Photos", "Settings"]);

    // An app that somebody opened does ask.
    void shell.api.fetch("/api/photos/v1/albums");
    await vi.waitFor(() => {
      expect(shell.reauthRequest()?.purpose).toBe("scope");
    });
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

const album = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:photos:album:${uuid(n)}`,
  title: `Album ${String(n)}`,
  description: "",
  count: 20,
  new_count: 0,
  never_opened: false,
  role: "viewer",
  shared: true,
  updated_at: new Date(Date.now() - n * 86_400_000).toISOString(),
  ...extra,
});
const picture = (n: number, by = "member-sam", fresh = true) => ({
  id: `stube:photos:asset:${uuid(100 + n)}`,
  added_by: by,
  new: fresh,
  thumb_v: "v1",
});
/** Answers the reads of the card: both album lists, one album's pictures and the members. */
function photos_of(
  {
    own = [] as unknown[],
    shared = [] as unknown[],
    pictures = [] as unknown[],
    current = () => "h",
  },
  asked: URL[] = [],
): (url: URL) => Promise<Response> | undefined {
  return (url) => {
    asked.push(url);
    if (url.pathname === "/api/v1/me/households")
      return Promise.resolve(
        Response.json({
          items: [{ id: current(), name: "Ziel", current: true }],
        }),
      );
    if (url.pathname === "/api/v1/household/members")
      return Promise.resolve(
        Response.json({ items: [{ id: "member-sam", display_name: "Sam" }] }),
      );
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(
        Response.json({
          items: url.searchParams.get("filter") === "shared" ? shared : own,
          next_cursor: null,
        }),
      );
    if (url.pathname.startsWith("/api/photos/v1/albums/"))
      return Promise.resolve(
        Response.json({ items: pictures, next_cursor: null }),
      );
    return undefined;
  };
}
const card = () => home()?.querySelector<HTMLElement>("[data-photos]");
const words = () => card()?.textContent.replaceAll(/\s+/g, " ") ?? "";
const carded = async () => {
  await vi.waitFor(() => {
    expect(card()).not.toBeNull();
  }, 5000);
};
const five = [1, 2, 3, 4, 5].map((n) => picture(n));

describe("Home: new photos", () => {
  it("the_newest_album_with_new_photos_is_shown", async () => {
    const asked: URL[] = [];
    const shell = await show(
      1280,
      "en",
      photos_of(
        {
          own: [album(3, { new_count: 2 })],
          shared: [album(1), album(2, { new_count: 12 })],
          pictures: [...five, picture(6, "member-sam", false)],
        },
        asked,
      ),
    );
    const open = vi.spyOn(shell.objects, "open").mockResolvedValue();
    await carded();

    expect(words()).toContain("12 new in Album 2 · 2 days ago");
    expect(card()?.querySelectorAll("img")).toHaveLength(5);
    expect(card()?.querySelector("img")?.getAttribute("src")).toContain(
      `/api/photos/v1/assets/${uuid(101)}/thumbnail/thumb?v=v1`,
    );
    expect(words()).toContain("+7");
    expect(
      asked.some((url) => url.pathname.endsWith(`${uuid(2)}/assets`)),
    ).toBe(true);
    expect(asked.some((url) => url.pathname.endsWith("/seen"))).toBe(false);

    await userEvent.click(page.getByRole("button", { name: "Open album" }));
    expect(open).toHaveBeenCalledWith(album(2).id);
  });

  it("a_picture_that_does_not_load_is_left_out", async () => {
    await show(
      1280,
      "en",
      photos_of({
        shared: [album(1, { new_count: 5 })],
        pictures: [...five.slice(1), picture(566)],
      }),
    );
    await vi.waitFor(() => {
      expect(card()?.querySelectorAll("img")).toHaveLength(4);
    }, 5000);
  });

  it("no_new_photos_no_card", async () => {
    const asked: URL[] = [];
    await show(1280, "en", photos_of({ shared: [album(1)] }, asked));
    await vi.waitFor(() => {
      expect(
        asked.filter((url) => url.pathname === "/api/photos/v1/albums"),
      ).toHaveLength(2);
    });
    await settled();

    expect(card()).toBeNull();
  });

  it.each([
    ["all read, one adder", 5, five, "New photos from Sam"],
    ["some unread", 12, five, "New photos"],
    ["two adders", 5, [...five.slice(1), picture(1, "other")], "New photos"],
  ])(
    "a_name_is_given_only_when_all_new_photos_were_read (%s)",
    async (_, count, pictures, title) => {
      await show(
        1280,
        "en",
        photos_of({ shared: [album(1, { new_count: count })], pictures }),
      );
      await carded();

      expect(card()?.querySelector("h2")?.textContent).toBe(title);
    },
  );

  it("a_household_switch_drops_late_photos", async () => {
    let answered = false;
    const late = photos_of({
      shared: [album(1, { new_count: 5 })],
      pictures: five,
      current: () => "another",
    });
    await show(1280, "en", (url) => {
      if (url.pathname === "/api/v1/me/households") answered = true;
      return late(url);
    });
    await vi.waitFor(() => {
      expect(answered).toBe(true);
    });
    await settled();

    expect(card()).toBeNull();
    expect(home()?.textContent).not.toContain("Album 1");
  });

  it("nothing_is_read_without_the_photos_app", async () => {
    const asked: URL[] = [];
    await show(
      1280,
      "en",
      photos_of({ shared: [album(1, { new_count: 5 })] }, asked),
      [app("files", "Files")],
    );
    await settled();

    expect(asked.some((url) => url.pathname.startsWith("/api/photos/"))).toBe(
      false,
    );
  });

  it.each([1440, 390, 320])("the_cards_fit_at_%ipx", async (width) => {
    const title = "Sommerferienbilder".repeat(5);
    const photos = photos_of({
      shared: [album(1, { new_count: 5, title })],
      pictures: five,
    });
    const files = files_of([hit(1)]);
    await show(width, "de", (url) =>
      url.pathname === "/api/v1/search" ? files(url) : photos(url),
    );
    await carded();
    await loaded();

    const first = card()?.getBoundingClientRect();
    const second = home()
      ?.querySelector("[data-recent]")
      ?.getBoundingClientRect();
    expect(home()?.scrollWidth).toBeLessThanOrEqual(width);
    expect(first?.left).toBe(heading()?.getBoundingClientRect().left);
    // Beside each other where there is room, else the photos first.
    if (width === 1440) expect(second?.top).toBe(first?.top);
    else expect(second?.top).toBeGreaterThanOrEqual(first?.bottom ?? 0);
    expect(words()).toContain(`5 neu in ${title}`);
  });
});

describe("Home: order of the parts", () => {
  const sections = () =>
    [...(home()?.querySelectorAll(".parts > section") ?? [])].map((section) =>
      section.hasAttribute("data-photos") ? "photos" : "files",
    );
  /** Both parts, the album reads held until `release` is called. */
  function held(shared: () => unknown[]) {
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const files = files_of([hit(1)]);
    const answer = (url: URL): Promise<Response> | undefined => {
      if (url.pathname === "/api/v1/search") return files(url);
      const photos = photos_of({ shared: shared(), pictures: five });
      if (url.pathname !== "/api/photos/v1/albums") return photos(url);
      return gate.then(async () => (await photos(url)) ?? nothing());
    };
    return {
      answer,
      release: () => {
        release();
      },
    };
  }
  /** What the list of parts looked like at each frame, so at each paint. */
  function watched() {
    const seen: string[] = [];
    let frame = 0;
    const look = () => {
      const now = sections().join();
      if (now && now !== seen.at(-1)) seen.push(now);
      frame = requestAnimationFrame(look);
    };
    look();
    return {
      seen,
      stop: () => {
        cancelAnimationFrame(frame);
      },
    };
  }
  const fresh = () => [album(1, { new_count: 5 })];
  const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

  it("files_wait_for_photos_that_come_within_a_second", async () => {
    const { answer, release } = held(fresh);
    const { seen, stop } = watched();
    await show(1280, "en", answer);
    await pause(300);
    expect(sections()).toEqual([]);

    release();
    await vi.waitFor(() => {
      expect(sections()).toEqual(["photos", "files"]);
    }, 5000);
    await pause(100);
    stop();
    expect(seen).toEqual(["photos,files"]);
  });

  const firstRow = () =>
    home()?.querySelector("[data-recent] button")?.getBoundingClientRect().top;

  it("photos_after_a_second_go_after_the_files", async () => {
    const { answer, release } = held(fresh);
    await show(390, "en", answer);
    await vi.waitFor(() => {
      expect(sections()).toEqual(["files"]);
    }, 5000);
    const before = firstRow();

    release();
    await vi.waitFor(() => {
      expect(sections()).toEqual(["files", "photos"]);
    }, 5000);
    expect(firstRow()).toBe(before);
  });

  it("a_new_album_on_return_goes_after_the_files", async () => {
    let albums: unknown[] = [];
    const { answer, release } = held(() => albums);
    await show(390, "en", answer);
    release();
    await vi.waitFor(() => {
      expect(sections()).toEqual(["files"]);
    }, 5000);
    await settled();
    const before = firstRow();

    albums = fresh();
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.waitFor(() => {
      expect(sections()).toEqual(["files", "photos"]);
    }, 5000);
    expect(firstRow()).toBe(before);
  });
});

describe("Home: the photos card", () => {
  it("the_pictures_open_the_album_and_add_no_stop", async () => {
    const shell = await show(
      1280,
      "en",
      photos_of({ shared: [album(1, { new_count: 12 })], pictures: five }),
    );
    const open = vi.spyOn(shell.objects, "open").mockResolvedValue();
    await carded();

    // Each picture fills its place.
    for (const picture of card()?.querySelectorAll("img") ?? []) {
      const box = picture.getBoundingClientRect();
      const place = picture.parentElement?.getBoundingClientRect();
      expect([box.left, box.top]).toEqual([place?.left, place?.top]);
    }
    const stops = [
      ...(card()?.querySelectorAll<HTMLElement>("button, a, [tabindex]") ?? []),
    ].filter((element) => element.tabIndex >= 0);
    expect(stops.map((element) => element.textContent.trim())).toEqual([
      "Open album",
    ]);
    expect(page.getByRole("button").elements()).not.toContain(
      card()?.querySelector(".pictures"),
    );

    card()?.querySelector("img")?.click();
    expect(open).toHaveBeenCalledWith(album(1).id);
  });
});
