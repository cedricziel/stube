import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { cdp, page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../packages/ui/test/axe.ts";
import { launcherApps } from "../../src/launcher/apps.ts";
import { DynamicApps } from "../../src/launcher/dynamic.ts";
import { loadTexts } from "../../src/texts/index.ts";
import LauncherHost from "./LauncherHost.svelte";
import "@stube/tokens/tokens.css";
import { filesFixture, manifestFixture, shellFixture } from "../fixtures.ts";

const views: ReturnType<typeof mount>[] = [];
const stops: (() => void)[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  for (const stop of stops.splice(0)) stop();
  vi.useRealTimers();
  document.body.replaceChildren();
});

function showLauncher(
  fetch: Parameters<typeof shellFixture>[0] = () =>
    Promise.resolve(Response.json({ items: [] })),
  /** The modules listed as apps, when a test needs other than the manifest's. */
  appModules?: ReturnType<typeof filesFixture>[],
) {
  const manifest = {
    ...manifestFixture,
    modules: ["files", "photos", "contacts", "calendar"].map((id) => ({
      ...filesFixture(),
      id,
    })),
  };
  const { shell } = shellFixture(fetch, { manifest });
  const discovery = new DynamicApps(shell, manifest.modules);
  stops.push(() => {
    discovery.dispose();
  });
  const onopen = vi.fn();
  const props = {
    shell,
    apps: launcherApps({
      ...manifestFixture,
      ...(appModules && { modules: appModules }),
      system_apps: ["search", "settings"],
    }),
    discovery,
    onopen,
  };
  views.push(mount(LauncherHost, { target: document.body, props }));
  flushSync();
  return { onopen, shell };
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

  it("names_the_space_of_somebody_else_in_german", async () => {
    await loadTexts("de");
    onTestFinished(async () => {
      await loadTexts("en");
    });
    const found = (n: number, rest: object) => ({
      id: `stube:files:folder:${String(n)}`,
      type: "files/folder",
      deep_link: `/files/folder/${String(n)}`,
      icon: "folder",
      snippet: "",
      updated_at: "2026-01-01T00:00:00Z",
      ...rest,
    });
    const space = { owner_name: "Robin", folders: [] as string[] };
    const items = [
      found(1, { title: "-", shared_space: { ...space, itself: true } }),
      found(2, {
        title: "Strom",
        shared_space: { ...space, folders: ["Verträge"] },
      }),
      found(3, { title: "Garten", shared_space: { folders: ["Haus"] } }),
    ];
    showLauncher(() => Promise.resolve(Response.json({ items })));
    await userEvent.keyboard("dateien");
    const lines = () =>
      [...document.querySelectorAll("[role=option]")]
        .map((row) => row.textContent.replaceAll(/\s+/g, " ").trim())
        .join("\n");
    await expect.poll(lines).toContain("Dateien von Robin");
    expect(lines()).toContain("Robin › Verträge");
    expect(lines()).toContain("Geteilte Dateien › Haus");
  });

  it("nothing_lies_over_the_field_on_a_phone_held_sideways", async () => {
    const touch = (enabled: boolean) =>
      (
        cdp() as unknown as {
          send: (method: string, params: object) => Promise<unknown>;
        }
      ).send("Emulation.setTouchEmulationEnabled", { enabled });
    await touch(true);
    await page.viewport(750, 338);
    try {
      showLauncher();
      const keys = document.querySelector<HTMLElement>(".keys");
      expect(keys).not.toBeNull();
      expect(keys?.checkVisibility()).toBe(false);
      await page.viewport(750, 800);
      expect(keys?.checkVisibility()).toBe(true);
    } finally {
      await touch(false);
      await page.viewport(1280, 800);
    }
  });

  it.each([
    ["a phone held sideways", 750, 338],
    ["a tablet", 1024, 768],
  ])("a_finger_or_escape_closes_it_on %s", async (_, width, height) => {
    const touch = (enabled: boolean) =>
      (
        cdp() as unknown as {
          send: (method: string, params: object) => Promise<unknown>;
        }
      ).send("Emulation.setTouchEmulationEnabled", { enabled });
    await touch(true);
    await page.viewport(width, height);
    try {
      showLauncher();
      const close = page.getByRole("button", { name: "Close" });
      await expect.element(close).toBeVisible();
      expect(await axeViolations(document.body)).toEqual([]);
      expect(close.elements()).toHaveLength(1);
      await userEvent.click(close);
      expect(document.querySelector("dialog")?.open).toBe(false);

      // A keyboard may be attached.
      for (const view of views.splice(0)) await unmount(view);
      showLauncher();
      await userEvent.keyboard("{Escape}");
      expect(document.querySelector("dialog")?.open).toBe(false);
    } finally {
      await touch(false);
      await page.viewport(1280, 800);
    }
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
    expect(document.getElementById(active)?.textContent.trim()).toBe(
      "Settings",
    );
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
    await expect
      .poll(() => document.body.textContent)
      .toContain("No apps or results match");
    expect(
      document.querySelector("[role=combobox]")?.getAttribute("aria-expanded"),
    ).toBe("false");
  });

  const READING = "Your photos are still being read.";
  /** A server that finds nothing, and whose photos are still being read or not. */
  const server = (reading: boolean) => (path: string) =>
    Promise.resolve(
      Response.json(
        path.startsWith("/api/photos/v1/status")
          ? { intelligence: { semantic: { enabled: true, reading } } }
          : { items: [] },
      ),
    );
  const withPhotos = ["files", "photos"].map((id) => ({
    ...filesFixture(),
    id,
  }));

  it("photo_results_say_that_photos_are_still_read", async () => {
    showLauncher(server(true), withPhotos);
    await userEvent.keyboard("z");
    expect(document.body.textContent).not.toContain(READING);
    await userEvent.keyboard("zz");
    await expect.poll(() => document.body.textContent).toContain(READING);
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("no_line_when_the_reading_is_done", async () => {
    const fetch = vi.fn(server(false));
    showLauncher(fetch, withPhotos);
    await userEvent.keyboard("zzz");
    await expect
      .poll(() => document.body.textContent)
      .toContain("No apps or results match");
    expect(fetch.mock.calls.map(([path]) => path)).toContain(
      "/api/photos/v1/status",
    );
    expect(document.body.textContent).not.toContain(READING);
  });

  it("does_not_ask_about_photos_without_the_app", async () => {
    const fetch = vi.fn(server(true));
    showLauncher(fetch, [filesFixture()]);
    await userEvent.keyboard("zzz");
    await expect
      .poll(() => document.body.textContent)
      .toContain("No apps or results match");
    expect(fetch.mock.calls.map(([path]) => path)).not.toContain(
      "/api/photos/v1/status",
    );
  });
});

const trip = [
  {
    id: "stube:files:file:0190aa00-0000-7000-8000-000000000003",
    type: "files/file",
    title: "Itinerary.md",
    icon: "file-text",
    snippet: "Meet at <b>Marienplatz</b>",
  },
  {
    id: "stube:photos:asset:0190aa00-0000-7000-8000-000000000004",
    type: "photos/asset",
    title: "Marienplatz",
    icon: "photos",
    snippet: "Munich",
  },
].map((hit) => ({ ...hit, deep_link: `/${hit.type}/${hit.id}` }));

function typeQuery(value: string) {
  const input = document.querySelector<HTMLInputElement>("[role=combobox]");
  if (!input) throw new Error("Missing launcher");
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

describe("launcher results", () => {
  it("one_request_after_fast_typing", async () => {
    vi.useFakeTimers();
    const fetch = vi.fn<Parameters<typeof shellFixture>[0]>(() =>
      Promise.resolve(Response.json({ items: trip })),
    );
    showLauncher(fetch);
    typeQuery("m");
    await vi.advanceTimersByTimeAsync(250);
    typeQuery("ma");
    await vi.advanceTimersByTimeAsync(150);
    typeQuery("Marienplatz & train");
    await vi.advanceTimersByTimeAsync(199);
    expect(fetch).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    // The albums are asked for on their own, once.
    expect(fetch.mock.calls.map(([url]) => url)).toEqual([
      "/api/v1/search?query=Marienplatz+%26+train&limit=8",
      "/api/v1/search?query=Marienplatz+%26+train&type=photos%2Falbum&limit=4",
    ]);
  });

  it("aborts_previous_request", async () => {
    vi.useFakeTimers();
    let finish!: (response: Response) => void;
    let signal: AbortSignal | null | undefined;
    showLauncher((_, init) => {
      signal = init?.signal;
      return new Promise<Response>((resolve) => {
        finish = resolve;
      });
    });
    typeQuery("Marienplatz");
    await vi.advanceTimersByTimeAsync(200);
    typeQuery("M");
    expect(signal?.aborted).toBe(true);
    finish(Response.json({ items: trip }));
    await vi.advanceTimersByTimeAsync(200);
    expect(document.body.textContent).not.toContain("Itinerary.md");
  });

  it("a_note_is_called_a_note_and_opens", async () => {
    const letter = {
      ...trip[0],
      id: "stube:files:file:0190aa00-0000-7000-8000-000000000005",
      title: "notes.md.pdf",
    };
    const { shell } = showLauncher(() =>
      Promise.resolve(Response.json({ items: [trip[0], letter] })),
    );
    typeQuery("Marienplatz");
    const row = (title: string) =>
      [...document.querySelectorAll<HTMLElement>("[role=option]")]
        .map((option) => option.innerText.replaceAll(/\s+/g, " ").trim())
        .find((text) => text.startsWith(title));
    await expect.poll(() => row("Itinerary.md")).toContain("Itinerary.md Note");
    expect(row("notes.md.pdf")).not.toContain("Note");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => shell.windows.deepLink())
      .toBe("/app" + (trip[0]?.deep_link ?? ""));
  });

  it.each([
    ["de", ["Einkaufen", "Shopping"]],
    ["en", ["Shopping", "Shopping"]],
  ])("a_first_list_has_its_%s_name", async (language, names) => {
    await loadTexts(language);
    onTestFinished(async () => {
      await loadTexts("en");
    });
    // Only the first list, which nobody renamed, comes with its German name as its text.
    const lists = ["<b>Einkaufen</b>", ""].map((snippet, index) => ({
      ...trip[0],
      id: `stube:tasks:list:${String(index)}`,
      type: "tasks/list",
      icon: "list",
      title: "Shopping",
      snippet,
      deep_link: `/tasks/lists/${String(index)}`,
    }));
    showLauncher(() => Promise.resolve(Response.json({ items: lists })));
    typeQuery("Einkaufen");
    await expect
      .poll(() =>
        [...document.querySelectorAll<HTMLElement>("[role=option]")].map(
          (option) => option.innerText.trim(),
        ),
      )
      .toEqual(names);
  });

  it("snippet_markup_rendered_as_text", async () => {
    const snippet = "<img src=x onerror=alert(1)>";
    showLauncher(() =>
      Promise.resolve(Response.json({ items: [{ ...trip[0], snippet }] })),
    );
    typeQuery("Marienplatz");
    await expect.poll(() => document.body.textContent).toContain(snippet);
    expect(document.querySelector("img")).toBeNull();
  });

  it("rate_limited_problem_keeps_apps_working", async () => {
    const { onopen } = showLauncher(() =>
      Promise.resolve(
        Response.json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many searches",
            status: 429,
          },
          {
            status: 429,
            headers: { "Content-Type": "application/problem+json" },
          },
        ),
      ),
    );
    typeQuery("files");
    await expect
      .poll(() => document.body.textContent)
      .toContain("Too many searches");
    await userEvent.keyboard("{Enter}");
    expect(onopen).toHaveBeenCalledWith(
      expect.objectContaining({ id: "files" }),
    );
  });

  it.each(trip)("opens_trip_results_by_deep_link $type", async (hit) => {
    const { shell } = showLauncher(() =>
      Promise.resolve(Response.json({ items: trip })),
    );
    typeQuery("Marienplatz");
    await expect
      .poll(() => document.querySelectorAll("[role=option]").length)
      .toBe(3);
    expect(document.body.textContent).toContain("Meet at Marienplatz");
    // Past the Files hit and its "Show all".
    if (hit.type === "photos/asset")
      await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => shell.windows.deepLink())
      .toBe("/app" + hit.deep_link);
  });

  it("a_contact_shows_its_book_and_opens", async () => {
    const id = "stube:contacts:card:0190aa00-0000-7000-8000-000000000005";
    const contact = {
      id,
      type: "contacts/card",
      title: "Ada Example",
      icon: "user",
      snippet: "",
      subtitle: "Dental Practice · Private",
      deep_link: `/contacts/contact/${id}`,
    };
    const { shell } = showLauncher(() =>
      Promise.resolve(Response.json({ items: [contact] })),
    );
    typeQuery("ada");
    await expect
      .poll(() => document.querySelector("[role=option]")?.textContent)
      .toContain("Dental Practice · Private");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => shell.windows.deepLink())
      .toBe("/app" + contact.deep_link);
  });

  it("an_event_shows_its_day_and_calendar_and_opens", async () => {
    const id = "0190aa00-0000-7000-8000-000000000006";
    const event = {
      id: `stube:calendar:event:${id}`,
      type: "calendar/event",
      title: "Dentist",
      icon: "calendar",
      snippet: "",
      subtitle: "Tue 23 Mar 2027, 10:00 · Private",
      deep_link: `/calendar/event/${id}?day=2027-03-23`,
    };
    const { shell } = showLauncher(() =>
      Promise.resolve(Response.json({ items: [event] })),
    );
    typeQuery("dentist");
    await expect
      .poll(() => document.querySelector("[role=option]")?.textContent)
      .toContain("Tue 23 Mar 2027, 10:00 · Private");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => shell.windows.deepLink())
      .toBe("/app" + event.deep_link);
  });

  it.each([
    ["de", "Ohne Titel", "Haushalt"],
    ["en", "Untitled", "Household"],
  ])("the_line_of_a_result_is_in_%s", async (language, title, place) => {
    await loadTexts(language);
    onTestFinished(async () => {
      await loadTexts("en");
    });
    const event = {
      ...trip[0],
      id: "stube:calendar:event:0190aa00-0000-7000-8000-000000000006",
      type: "calendar/event",
      title: "Untitled",
      icon: "calendar",
      snippet: "",
      subtitle: "Household",
      line: { place: "household", untitled: true },
    };
    showLauncher(() => Promise.resolve(Response.json({ items: [event] })));
    typeQuery("dentist");
    await expect
      .poll(() =>
        document
          .querySelector<HTMLElement>("[role=option]")
          ?.innerText.split(/\s*\n\s*/),
      )
      .toEqual([title, place]);
  });

  it("reopening_drops_revoked_results", async () => {
    const fetch = vi
      .fn(() => Promise.resolve(Response.json({ items: trip.slice(1) })))
      .mockResolvedValueOnce(Response.json({ items: trip }));
    showLauncher(fetch);
    typeQuery("Marienplatz");
    await expect
      .poll(() => document.body.textContent)
      .toContain("Itinerary.md");
    await userEvent.keyboard("{Escape}");
    const button = document.querySelector("button");
    if (!button) throw new Error("Missing launcher button");
    await userEvent.click(button);
    expect(
      document.querySelector<HTMLInputElement>("[role=combobox]")?.value,
    ).toBe("");
    typeQuery("Marienplatz");
    expect(document.body.textContent).not.toContain("Itinerary.md");
    await expect.poll(() => document.body.textContent).toContain("Marienplatz");
    expect(document.body.textContent).not.toContain("Itinerary.md");
  });
});

const album = {
  id: "stube:photos:album:0190aa00-0000-7000-8000-000000000005",
  type: "photos/album",
  title: "Urlaub in Ligurien",
  icon: "photos",
  snippet: "",
  deep_link:
    "/photos/album/stube:photos:album:0190aa00-0000-7000-8000-000000000005",
};

/** Answers the album request with `albums` and every other with `items`. */
const answer = (albums: unknown[], items: unknown[]) => (url: string) =>
  Promise.resolve(
    Response.json({ items: url.includes("type=photos") ? albums : items }),
  );

describe("launcher albums", () => {
  it("shows_matching_albums_first_as_title_and_album_and_opens_one_in_one_step", async () => {
    const { shell } = showLauncher(answer([album], trip));
    typeQuery("Urlaub");
    await expect
      .poll(() => document.querySelectorAll("[role=option]").length)
      .toBe(4);
    const rows = [...document.querySelectorAll("[role=option]")];
    expect(rows[0]?.textContent.replaceAll(/\s+/g, " ").trim()).toBe(
      "Urlaub in Ligurien Album",
    );
    expect(
      [...document.querySelectorAll(".section")].map((h) =>
        h.textContent.trim(),
      ),
    ).toEqual(["Albums", "Files", "Photos"]);
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => shell.windows.deepLink())
      .toBe("/app" + album.deep_link);
  });

  it("an_album_in_the_general_results_is_shown_once", async () => {
    showLauncher(answer([album], [album, ...trip]));
    typeQuery("Urlaub");
    await expect
      .poll(() => document.querySelectorAll("[role=option]").length)
      .toBe(4);
    expect(document.body.textContent.split("Urlaub in Ligurien")).toHaveLength(
      2,
    );
  });

  it("a_failing_album_request_keeps_the_other_results", async () => {
    showLauncher((url) =>
      url.includes("type=photos")
        ? Promise.resolve(new Response("{}", { status: 400 }))
        : Promise.resolve(Response.json({ items: trip })),
    );
    typeQuery("Marienplatz");
    await expect
      .poll(() => document.querySelectorAll("[role=option]").length)
      .toBe(3);
    expect(document.body.textContent).toContain("Itinerary.md");
  });
});

const texts = (selector: string) =>
  [...document.querySelectorAll(selector)].map((el) =>
    el.textContent.replaceAll(/\s+/g, " ").trim(),
  );

const photosFixture = () => {
  const files = filesFixture();
  return {
    ...files,
    id: "photos",
    surface: { ...files.surface, nav: { name: "Photos", icon: "photos" } },
  };
};
const withModules = [filesFixture(), photosFixture()];

describe("launcher panel", () => {
  const found = async () => {
    const shown = showLauncher(answer([album], trip), withModules);
    typeQuery("Marienplatz");
    await expect
      .poll(() => texts(".section"))
      .toEqual(["Albums", "Files", "Photos"]);
    return shown;
  };

  it("says_how_to_close_and_move", () => {
    showLauncher();
    expect(texts("dialog kbd")).toEqual(["Esc", "↑", "↓", "Enter", "Esc"]);
  });

  it("filters_by_the_apps_that_answered", async () => {
    showLauncher();
    expect(document.querySelector("[role=radiogroup]")).toBeNull();
    document.body.replaceChildren();
    await found();
    expect(texts("[role=radiogroup] label")).toEqual([
      "All",
      "Files",
      "Photos",
    ]);
    await userEvent.click(
      page.getByRole("radiogroup").getByText("Photos", { exact: true }),
    );
    expect(texts(".section")).toEqual(["Albums", "Photos"]);
    expect(document.body.textContent).not.toContain("Itinerary.md");
    typeQuery("Marienplat");
    await expect.poll(() => texts(".section")).toContain("Files");
  });

  it("show_all_opens_the_files_search_with_the_words", async () => {
    const { shell } = await found();
    const all = [
      ...document.querySelectorAll<HTMLElement>("[role=option]"),
    ].filter((o) => o.textContent.includes("Show all"));
    expect(all).toHaveLength(1);
    const [link] = all;
    if (!link) throw new Error("no Show all");
    await userEvent.click(link);
    await expect
      .poll(() => shell.windows.deepLink())
      .toBe("/app/files/search?q=Marienplatz");
  });

  it("clears_the_words_with_its_own_button_and_keeps_the_keyboard", async () => {
    showLauncher();
    expect(
      page.getByRole("button", { name: "Clear search" }).query(),
    ).toBeNull();
    typeQuery("zzz");
    await userEvent.click(page.getByRole("button", { name: "Clear search" }));
    const input = document.querySelector<HTMLInputElement>("[role=combobox]");
    expect(input?.value).toBe("");
    expect(document.activeElement).toBe(input);
  });

  it("heads_the_albums_with_the_photos_icon", async () => {
    await found();
    expect(
      [...document.querySelectorAll(".section")].map(
        (heading) => heading.querySelectorAll("svg").length,
      ),
    ).toEqual([1, 1, 1]);
  });

  it("keeps_the_key_hints_in_view_below_a_long_list", async () => {
    const many = Array.from({ length: 30 }, (_, n) => ({
      ...trip[0],
      id: `stube:files:file:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`,
    }));
    const files = paged(() => many);
    showLauncher(
      (url) => (url.includes("type=photos") ? answer([], [])(url) : files(url)),
      withModules,
    );
    typeQuery("Marienplatz");
    const rows = () => document.querySelectorAll("[role=option]").length;
    await expect.poll(rows).toBeGreaterThan(8);
    while (moreRow()) {
      const before = rows();
      await userEvent.click(moreRow() ?? document.body);
      await expect.poll(rows).toBeGreaterThan(before);
    }
    expect(rows()).toBeGreaterThan(29);
    const dialog = document.querySelector("dialog");
    const hints = document.querySelector("dialog .keys");
    if (!dialog || !hints) throw new Error("no hints");
    expect(dialog.scrollHeight).toBeGreaterThan(dialog.clientHeight);
    expect(hints.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      dialog.getBoundingClientRect().bottom,
    );
  });

  it("fills_in_a_row_of_pictures_and_dates_without_moving_rows", async () => {
    showLauncher((url) => {
      if (url.includes("/assets/"))
        return Promise.resolve(
          Response.json({ taken_local: "2026-07-12T10:00:00Z" }),
        );
      return Promise.resolve(
        Response.json({
          items: url.includes("type=photos")
            ? []
            : [{ ...trip[0], subtitle: "Home › Trips" }, trip[1]],
        }),
      );
    });
    typeQuery("Marienplatz");
    await expect
      .poll(() => document.querySelectorAll("[role=option]").length)
      .toBe(3);
    const boxes = () =>
      [...document.querySelectorAll("[role=option]")].map(
        // Layout may differ in the last bits between two reads.
        (o) => Math.round(o.getBoundingClientRect().height),
      );
    const before = boxes();
    await expect
      .poll(() => document.body.textContent)
      .toContain("Home › Trips");
    await expect.poll(() => document.body.textContent).toContain("2026");
    expect(boxes()).toEqual(before);
    expect(document.querySelector("[role=option] .picture")).not.toBeNull();
  });

  it("has_no_axe_violations", async () => {
    await found();
    expect(await axeViolations(document.body)).toEqual([]);
  });
});

const photos = (count: number) =>
  Array.from({ length: count }, (_, n) => ({
    ...trip[1],
    id: `stube:photos:asset:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`,
  }));

const at = (selector: string) => {
  const found = document.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
};

describe("launcher panel pictures and paths", () => {
  it("fills_the_row_with_equal_tiles", async () => {
    showLauncher(answer([], photos(8)), withModules);
    typeQuery("Marienplatz");
    await expect
      .poll(() => document.querySelectorAll("[role=option].tile").length)
      .toBe(8);
    const tiles = [...document.querySelectorAll("[role=option].tile")].map(
      (o) => o.getBoundingClientRect(),
    );
    const row = tiles.filter((box) => box.top === tiles[0]?.top);
    const list = at("[role=listbox]");
    const inner =
      list.getBoundingClientRect().right -
      parseFloat(getComputedStyle(list).paddingRight);
    expect(new Set(row.map((box) => Math.round(box.width))).size).toBe(1);
    expect(Math.abs((row.at(-1)?.right ?? 0) - inner)).toBeLessThan(2);
  });

  it("rings_the_chosen_picture_and_fills_a_chosen_row", async () => {
    showLauncher(answer([], [...photos(2), trip[0]]), withModules);
    typeQuery("Marienplatz");
    await expect
      .poll(() => document.querySelector("[role=option].tile"))
      .not.toBeNull();
    const filled = (option: HTMLElement) =>
      getComputedStyle(option).backgroundColor !== "rgba(0, 0, 0, 0)";
    const tile = at("[role=option].tile[aria-selected=true]");
    expect(filled(tile)).toBe(false);
    const picture = at("[aria-selected=true] .picture");
    expect(getComputedStyle(picture).boxShadow).not.toBe("none");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(
      filled(at("[role=option]:not(.tile, .card)[aria-selected=true]")),
    ).toBe(true);
  });

  it("shortens_a_long_path_before_the_last_folder", async () => {
    const above = Array.from({ length: 12 }, (_, n) => `Folder ${String(n)}`);
    const subtitle = ["Home", ...above, "Wohnung"].join(" › ");
    showLauncher(answer([], [{ ...trip[0], subtitle }]), withModules);
    typeQuery("Marienplatz");
    await expect.poll(() => document.body.textContent).toContain("Wohnung");
    const last = at("[role=option] .last");
    expect(last.textContent).toBe("Wohnung");
    expect(last.scrollWidth).toBeLessThanOrEqual(last.clientWidth);
    const rest = at("[role=option] .above");
    expect(rest.scrollWidth).toBeGreaterThan(rest.clientWidth);
    // The mark before the last folder is not cut away with the ones above it.
    const mark = at("[role=option] .mark");
    expect(mark.textContent).toBe(" › ");
    expect(mark.scrollWidth).toBeLessThanOrEqual(mark.clientWidth);
    // Spaces at the edges of the pieces are kept.
    expect(getComputedStyle(at("[role=option] .found")).whiteSpace).toBe("pre");
    expect(at("[role=option] .line").textContent).toBe(
      `${subtitle} · Meet at Marienplatz`,
    );
  });

  it("cuts_the_found_words_before_any_folder", async () => {
    const snippet = "found word ".repeat(40);
    showLauncher(
      answer([], [{ ...trip[0], subtitle: "Home › Docs", snippet }]),
      withModules,
    );
    typeQuery("Marienplatz");
    await expect.poll(() => document.body.textContent).toContain("Docs");
    const folder = at("[role=option] .above");
    const text = document.createRange();
    text.selectNodeContents(folder);
    expect(folder.getBoundingClientRect().width).toBeGreaterThanOrEqual(
      text.getBoundingClientRect().width - 0.01,
    );
  });
});

describe("launcher covers", () => {
  const albums = (...titles: string[]) =>
    titles.map((title, n) => ({
      ...album,
      id: `stube:photos:album:0190aa00-0000-7000-8000-00000000001${String(n)}`,
      title,
    }));

  /** The name and the line under it of each cover, as they are laid out. */
  const covers = async (...titles: string[]) => {
    showLauncher(answer(albums(...titles), []), withModules);
    typeQuery("Urlaub");
    await expect
      .poll(() => document.querySelectorAll("[role=option].card").length)
      .toBe(titles.length);
    return [...document.querySelectorAll("[role=option].card .hit")].map(
      (hit) => {
        const [name, line] = [...hit.children];
        if (!name || !line) throw new Error("no name or line");
        return {
          name: name.getBoundingClientRect(),
          line: line.getBoundingClientRect(),
        };
      },
    );
  };

  it("keeps_no_empty_line_when_every_name_in_the_row_fits_one", async () => {
    const [first, second] = await covers("Rom", "Ligurien");
    if (!first || !second) throw new Error("no covers");
    expect(first.name.height).toBeLessThan(first.line.height * 2);
    expect(Math.round(first.line.top)).toBe(Math.round(second.line.top));
  });

  it("keeps_the_lines_of_a_row_level_when_one_name_wraps", async () => {
    const [first, second] = await covers(
      "Rom",
      "Sommerferien an der ligurischen Küste",
    );
    if (!first || !second) throw new Error("no covers");
    expect(second.name.height).toBeGreaterThan(second.line.height * 1.5);
    expect(Math.round(first.line.top)).toBe(Math.round(second.line.top));
  });
});

/** A search that answers `visible()` in pages of at most `pageSize`, resumed by its cursor. */
const paged =
  (visible: () => unknown[], pageSize = 100) =>
  (url: string) => {
    const params = new URL(url, "https://stube.test").searchParams;
    const all = params.has("type") ? [] : visible();
    const from = Number(params.get("cursor") ?? 0);
    const to = from + Math.min(Number(params.get("limit")), pageSize);
    return Promise.resolve(
      Response.json({
        items: all.slice(from, to),
        next_cursor: to < all.length ? String(to) : null,
      }),
    );
  };

const titled = (count: number) =>
  photos(count).map((hit, n) => ({ ...hit, title: `Photo ${String(n)}` }));
const titles = () =>
  [...document.querySelectorAll("[role=option].tile")].map((o) =>
    o.querySelector(".hit span")?.textContent.trim(),
  );
const named = (from: number, to: number) =>
  Array.from({ length: to - from }, (_, n) => `Photo ${String(from + n)}`);
const moreRow = () =>
  [...document.querySelectorAll<HTMLElement>("[role=option]")].find((o) =>
    /more results/i.test(o.textContent),
  );
const chosenRow = () =>
  document
    .querySelector("[role=option][aria-selected=true]")
    ?.textContent.replaceAll(/\s+/g, " ")
    .trim();
const status = () => at("dialog [role=status]").textContent.trim();

describe("launcher more results", () => {
  const shown = async (fetch: (url: string) => Promise<Response>) => {
    showLauncher(fetch, withModules);
    typeQuery("Marienplatz");
    await expect.poll(() => titles()).toEqual(named(0, 8));
  };
  /** The row below the results, reached with the keyboard. */
  const askForMore = () => userEvent.keyboard("{ArrowUp}{Enter}");

  it("reaches_the_rest_by_keyboard_and_says_when_it_ends", async () => {
    await shown(paged(() => titled(30)));
    await askForMore();
    await expect.poll(() => titles()).toEqual(named(0, 28));
    expect(document.querySelector("dialog")?.open).toBe(true);
    expect(chosenRow()).toContain("Photo 8");
    expect(await axeViolations(document.body)).toEqual([]);

    await userEvent.keyboard("{ArrowUp}".repeat(9));
    expect(chosenRow()).toBe("More results");
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => titles()).toEqual(named(0, 30));
    expect(moreRow()).toBeUndefined();
    expect(status()).toBe("All results shown.");
  });

  it("offers_no_more_when_the_first_page_holds_everything", async () => {
    showLauncher(paged(() => titled(3)));
    typeQuery("Marienplatz");
    await expect.poll(() => titles()).toEqual(named(0, 3));
    expect(moreRow()).toBeUndefined();
  });

  it("follows_the_cursor_when_one_page_is_not_enough", async () => {
    const fetch = vi.fn(paged(() => titled(30), 10));
    await shown(fetch);
    await askForMore();
    await expect.poll(() => titles()).toEqual(named(0, 28));
    expect(fetch.mock.calls.map(([url]) => url)).toContain(
      "/api/v1/search?query=Marienplatz&limit=18&cursor=10",
    );
  });

  it("drops_a_result_withdrawn_since_it_was_shown", async () => {
    let visible = titled(12);
    await shown(paged(() => visible));
    visible = visible.filter((hit) => hit.title !== "Photo 3");
    await askForMore();
    await expect
      .poll(() => titles())
      .toEqual(named(0, 12).filter((title) => title !== "Photo 3"));
  });

  it("forgets_a_page_that_arrives_after_the_words_changed", async () => {
    let finish: (() => void) | undefined;
    let signal: AbortSignal | null | undefined;
    const answers = paged(() => titled(30));
    showLauncher((url, init) => {
      if (!url.includes("limit=28")) return answers(url);
      signal = init?.signal;
      return new Promise<Response>((resolve) => {
        finish = () => {
          void answers(url).then(resolve);
        };
      });
    }, withModules);
    typeQuery("Marienplatz");
    await expect.poll(() => titles()).toEqual(named(0, 8));
    await askForMore();
    await expect
      .poll(() => document.body.textContent)
      .toContain("Loading more results");
    typeQuery("Marienplat");
    expect(signal?.aborted).toBe(true);
    finish?.();
    await expect.poll(() => titles()).toEqual(named(0, 8));
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(titles()).toEqual(named(0, 8));
  });

  it("keeps_the_rows_when_a_page_fails_and_retries", async () => {
    let broken = true;
    const answers = paged(() => titled(30));
    await shown((url) =>
      broken && url.includes("limit=28")
        ? Promise.resolve(new Response("{}", { status: 500 }))
        : answers(url),
    );
    await askForMore();
    await expect.poll(status).toContain("More results couldn't be loaded.");
    expect(titles()).toEqual(named(0, 8));
    broken = false;
    expect(chosenRow()).toBe("Try loading more results again");
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => titles()).toEqual(named(0, 28));
    expect(status()).toBe("");
  });
});

/** A general answer with files and a few photos, and every photo when only those are asked for. */
const mixed =
  (all: () => unknown[], photosInMix = 3) =>
  (url: string) => {
    const params = new URL(url, "https://stube.test").searchParams;
    const type = params.get("type");
    const from = Number(params.get("cursor") ?? 0);
    const found =
      type === "photos/asset"
        ? all()
        : type
          ? []
          : [trip[0], ...all().slice(0, photosInMix)];
    const to = from + Number(params.get("limit"));
    return Promise.resolve(
      Response.json({
        items: found.slice(from, to),
        next_cursor: to < found.length ? String(to) : null,
      }),
    );
  };

describe("launcher photos", () => {
  const allRow = () =>
    [...document.querySelectorAll<HTMLElement>("[role=option]")].find((o) =>
      /^\s*Show all( \d+)?\s*$/.test(o.textContent),
    );
  const shown = async (fetch: (url: string) => Promise<Response>) => {
    showLauncher(fetch, withModules);
    typeQuery("Marienplatz");
    await expect.poll(() => titles()).toEqual(named(0, 4));
  };

  it("shows_four_and_says_how_many_there_are", async () => {
    await shown(mixed(() => titled(38)));

    expect(allRow()?.textContent.trim()).toBe("Show all 38");
    const tops = [...document.querySelectorAll("[role=option].tile")].map((o) =>
      Math.round(o.getBoundingClientRect().top),
    );
    expect(new Set(tops).size, "one row").toBe(1);
  });

  it("shows_all_of_them_by_keyboard_and_goes_on_at_the_first_new_one", async () => {
    await shown(mixed(() => titled(38)));
    while (!chosenRow()?.includes("Show all 38"))
      await userEvent.keyboard("{ArrowDown}");
    await userEvent.keyboard("{Enter}");

    await expect.poll(() => titles()).toEqual(named(0, 38));
    expect(chosenRow()).toContain("Photo 4");
    expect(allRow()).toBeUndefined();
    expect(moreRow()).toBeUndefined();
    expect(texts(".section")).toEqual(["Photos"]);
    expect(document.querySelector("dialog")?.open).toBe(true);
    expect(await axeViolations(document.body)).toEqual([]);

    await userEvent.click(
      page.getByRole("radiogroup").getByText("All", { exact: true }),
    );
    expect(titles()).toEqual(named(0, 4));
  });

  it("names_no_number_it_does_not_know_and_reads_on", async () => {
    await shown(mixed(() => titled(130)));
    expect(allRow()?.textContent.trim()).toBe("Show all");

    await userEvent.click(allRow() ?? document.body);
    await expect.poll(() => titles()).toEqual(named(0, 100));
    await userEvent.click(moreRow() ?? document.body);

    await expect.poll(() => titles()).toEqual(named(0, 130));
    expect(moreRow()).toBeUndefined();
  });

  it("offers_nothing_more_where_all_are_shown", async () => {
    await shown(mixed(() => titled(4)));

    expect(allRow()).toBeUndefined();
  });

  it("keeps_the_photos_of_the_answer_when_the_others_cannot_be_read", async () => {
    const answers = mixed(() => titled(38));
    showLauncher(
      (url) =>
        url.includes("type=photos%2Fasset")
          ? Promise.resolve(new Response("{}", { status: 500 }))
          : answers(url),
      withModules,
    );
    typeQuery("Marienplatz");

    await expect.poll(() => titles()).toEqual(named(0, 3));
    expect(allRow()).toBeUndefined();
    expect(status()).toBe("");
  });

  it("shows_other_results_that_many_better_photos_stand_before", async () => {
    const all = titled(60);
    const notes = Array.from({ length: 12 }, (_, n) => ({
      ...trip[0],
      id: `stube:files:file:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`,
      title: `Note ${String(n)}.md`,
    }));
    const asked: string[] = [];
    showLauncher((url) => {
      asked.push(url);
      const params = new URL(url, "https://stube.test").searchParams;
      return params.has("type")
        ? mixed(() => all)(url)
        : paged(() => [...all, ...notes])(url);
    }, withModules);
    typeQuery("Marienplatz");
    const shownNotes = () =>
      texts("[role=option]").filter((text) => text.startsWith("Note ")).length;

    await expect.poll(() => titles()).toEqual(named(0, 4));
    expect(texts(".section")).toEqual(["Photos", "Files"]);
    expect(shownNotes()).toBe(8);
    expect(
      asked.filter((url) =>
        url.startsWith("/api/v1/search?query=Marienplatz&limit"),
      ),
    ).toHaveLength(2);

    await userEvent.click(moreRow() ?? document.body);
    await expect.poll(shownNotes).toBe(12);
    expect(titles()).toEqual(named(0, 4));
    expect(moreRow()).toBeUndefined();
  });

  const notes = (count: number) =>
    Array.from({ length: count }, (_, n) => ({
      ...trip[0],
      id: `stube:files:file:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`,
      title: `Note ${String(n)}.md`,
    }));
  const shownNotes = () =>
    texts("[role=option]").filter((text) => text.startsWith("Note ")).length;
  /** A search with a list of its own for photos, for albums and for everything. */
  const lists =
    (found: { photos?: unknown[]; albums?: unknown[]; all: unknown[] }) =>
    (url: string) => {
      const type = new URL(url, "https://stube.test").searchParams.get("type");
      const list =
        type === "photos/asset"
          ? found.photos
          : type === "photos/album"
            ? found.albums
            : found.all;
      return paged(() => list ?? [])(url.replace(/&type=[^&]*/, ""));
    };
  const filter = (name: string) =>
    userEvent.click(
      page.getByRole("radiogroup").getByText(name, { exact: true }),
    );

  it("shows_photos_that_only_their_own_search_found_after_the_others", async () => {
    await shown(lists({ photos: titled(38), all: notes(30) }));

    expect(texts(".section")).toEqual(["Files", "Photos"]);
    expect(shownNotes()).toBe(8);
    expect(allRow()?.textContent.trim()).toBe("Show all 38");

    await filter("Photos");
    expect(titles()).toEqual(named(0, 38));
    expect(shownNotes()).toBe(0);
  });

  it("shows_all_photos_beside_the_app_of_the_same_name", async () => {
    showLauncher(
      mixed(() => titled(38)),
      withModules,
    );
    typeQuery("Photos");
    await expect.poll(() => titles()).toEqual(named(0, 4));
    expect(texts("[role=option]")[0]).toBe("Photos");

    await userEvent.click(allRow() ?? document.body);

    await expect.poll(() => titles()).toEqual(named(0, 38));
    expect(chosenRow()).toContain("Photo 4");
  });

  it("offers_further_albums_among_the_photos", async () => {
    const albums = Array.from({ length: 6 }, (_, n) => ({
      ...album,
      id: album.id.replace(/5$/, String(n)),
      title: `Album ${String(n)}`,
    }));
    const shownAlbums = () =>
      texts("[role=option]").filter((text) => /^Album \d/.test(text)).length;
    await shown(lists({ photos: titled(5), albums, all: titled(3) }));
    await filter("Photos");
    expect(shownAlbums()).toBe(4);

    await userEvent.click(moreRow() ?? document.body);

    await expect.poll(shownAlbums).toBe(6);
    expect(titles()).toEqual(named(0, 5));
    expect(moreRow()).toBeUndefined();
  });

  it("adds_twenty_results_however_many_there_are", async () => {
    const photos = titled(60);
    await shown(lists({ photos, all: [...photos, ...notes(300)] }));
    for (const count of [28, 48, 68, 88, 108]) {
      await userEvent.click(moreRow() ?? document.body);
      await expect.poll(shownNotes).toBe(count);
    }
  });

  it("says_that_all_are_shown_only_where_nothing_more_is_offered", async () => {
    await shown(
      lists({ photos: titled(130), all: [...titled(3), ...notes(30)] }),
    );
    await userEvent.click(allRow() ?? document.body);
    await userEvent.click(moreRow() ?? document.body);
    await expect.poll(status).toBe("All results shown.");

    await filter("All");

    expect(moreRow()).toBeDefined();
    expect(status()).toBe("");
  });
});

describe("launcher songs", () => {
  const song = {
    id: "stube:music:track:0190aa00-0000-7000-8000-000000000007",
    type: "music/track",
    title: "Wellen",
    icon: "music",
    deep_link: "/music/track/7",
    snippet: "",
    subtitle: "Ida Nord · Lieder vom Meer",
  };
  const songRow = () => at("[role=option]");
  /** Music finds a track by its full ID only. */
  const asksFor = (url: string) =>
    decodeURIComponent(url).endsWith(`/api/music/v1/tracks/${song.id}`);

  it.each([
    [222_000, "3:42"],
    [3_723_400, "1:02:03"],
    [59_600, "0:59"],
  ])("says_how_long_a_song_of_%i_ms_is", async (duration_ms, length) => {
    let reply: (() => void) | undefined;
    showLauncher(
      (url) =>
        asksFor(url)
          ? new Promise((resolve) => {
              reply = () => {
                resolve(Response.json({ duration_ms }));
              };
            })
          : answer([], [song])(url),
      withModules,
    );
    typeQuery("Wellen");
    await expect.poll(() => reply).toBeDefined();
    const before = songRow().getBoundingClientRect().height;
    reply?.();

    await expect.poll(() => texts("[role=option] .length")).toEqual([length]);
    expect(texts("[role=option]")[0]).toContain("Ida Nord · Lieder vom Meer");
    expect(songRow().getBoundingClientRect().height).toBe(before);
    const end = at(".length").getBoundingClientRect().right;
    expect(songRow().getBoundingClientRect().right - end).toBeLessThan(20);
  });

  it.each([
    ["is_not_known", () => Response.json({ duration_ms: null })],
    ["cannot_be_read", () => new Response("{}", { status: 403 })],
  ])("keeps_the_row_when_the_length_%s", async (_, reply) => {
    const asked = vi.fn(reply);
    showLauncher(
      (url) =>
        asksFor(url) ? Promise.resolve(asked()) : answer([], [song])(url),
      withModules,
    );
    typeQuery("Wellen");
    await expect.poll(() => asked.mock.calls.length).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(texts("[role=option]")[0]).toBe("Wellen Ida Nord · Lieder vom Meer");
  });
});
