import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:${String(Math.floor(n / 60)).padStart(2, "0")}:${String(n % 60).padStart(2, "0")}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const album = (n: number) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

/** Opens this route at this width: `tiles` photos in one month and two pages of albums. */
async function openAt(
  width: number,
  route = "/",
  tiles = 60,
  news = 0,
  locale = "en",
  home = true,
) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
    session: { kind: "user", role: "member", locale },
  });
  const requests: string[] = [];
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    // The switch's number reads the shared list beside every visit; these tests are about the own one.
    // The sidebar's reads, in the largest pages, are not the ones counted here.
    if (url.searchParams.has("limit")) {
      const items =
        news && url.searchParams.get("filter") !== "shared"
          ? [{ ...album(1), new_count: news }]
          : [];
      return Promise.resolve(json({ items, next_cursor: null }));
    }
    // Upload shows to a member with a home space.
    if (url.pathname === "/api/files/v1/spaces" && home)
      return Promise.resolve(
        json({
          items: [{ id: "s1", kind: "home", root: "stube:files:folder:f1" }],
        }),
      );
    if (url.pathname === "/api/v1/me/households")
      return Promise.resolve(json({ items: [{ id: "h1", current: true }] }));
    if (url.searchParams.get("filter") === "shared")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    requests.push(url.pathname);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count: tiles, etag: '"b"' }] }),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(
        json({ items: Array.from({ length: tiles }, (_, n) => tile(n + 1)) }),
      );
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(
        url.searchParams.get("cursor") === "c2"
          ? json({ items: [album(3), album(4)], next_cursor: null })
          : json({ items: [album(1), album(2)], next_cursor: "c2" }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  return { ctx, element, requests };
}

const sections = () =>
  document.querySelectorAll<HTMLElement>("nav[data-photos-sections]");
const navEl = (): HTMLElement => {
  const [only, ...rest] = sections();
  if (!only || rest.length > 0)
    throw new Error("expected exactly one section navigation");
  return only;
};
const navButton = (label: string) =>
  [...navEl().querySelectorAll<HTMLButtonElement>("button")].find(
    (button) => button.textContent.trim() === label,
  );
const options = () => [
  ...document.querySelectorAll<HTMLElement>('[role="option"]'),
];
const grid = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>(
    '[aria-label="Photo timeline"]',
  );
  if (!found) throw new Error("expected the grid");
  return found;
};
const albumRequests = (requests: string[]) =>
  requests.filter((path) => path === "/api/photos/v1/albums");

describe("Photos tabs at phone width", () => {
  /** The two tabs and the buttons beside them: all on the screen, none over another. */
  const controls = () => [
    ...navEl().querySelectorAll<HTMLElement>("button"),
    ...[...document.querySelectorAll<HTMLElement>("button")].filter(
      (b) =>
        ["Select", "Upload", "New album"].includes(b.textContent.trim()) &&
        b.checkVisibility(),
    ),
  ];
  function expectWhole(width: number) {
    const boxes = controls().map((b) => b.getBoundingClientRect());
    for (const [index, box] of boxes.entries()) {
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(width);
      for (const other of boxes.slice(index + 1))
        expect(
          other.left >= box.right - 0.5 ||
            other.right <= box.left + 0.5 ||
            other.top >= box.bottom - 0.5 ||
            other.bottom <= box.top + 0.5,
        ).toBe(true);
    }
  }
  const heading = () => {
    const shown = [...document.querySelectorAll<HTMLElement>("h1")].filter(
      (h) => h.checkVisibility(),
    );
    if (shown.length !== 1 || !shown[0])
      throw new Error("expected one heading");
    return shown[0];
  };

  it("the_tabs_take_the_titles_place_at_390px", async () => {
    const { element } = await openAt(390);
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    const host = element.getBoundingClientRect();

    const nav = navEl().getBoundingClientRect();
    expect(nav.bottom).toBeLessThan(
      options()[0]?.getBoundingClientRect().top ?? 0,
    );
    expect(nav.top - host.top).toBeLessThan(16);
    expect(navButton("Timeline")?.getAttribute("aria-current")).toBe("page");
    for (const button of navEl().querySelectorAll("button")) {
      expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    }
    // The heading still names the view to a screen reader, and takes no room.
    expect(heading().textContent).toBe("Timeline");
    expect(heading().getBoundingClientRect().width).toBeLessThanOrEqual(1);
    expectWhole(390);
    // Nothing of Photos' own lies under the content.
    expect(grid().getBoundingClientRect().bottom).toBeCloseTo(host.bottom, 0);
  });

  it("the_first_tab_keeps_its_name_in_favourites", async () => {
    await openAt(390, "/?view=favourites");
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });

    expect(navButton("Timeline")?.getAttribute("aria-current")).toBe("page");
    expect(heading().textContent).toBe("Favourites");
  });

  for (const route of ["/", "/albums"]) {
    it(`the_tabs_and_buttons_are_whole_at_320px_on_${route === "/" ? "the_timeline" : "albums"}`, async () => {
      await openAt(320, route);
      await waitFor(() => {
        expect(
          route === "/"
            ? options().length
            : document.body.textContent.indexOf("Album 2"),
        ).toBeGreaterThan(0);
      });

      expectWhole(320);
      // What does not fit beside the tabs moves down together.
      const tops = controls()
        .filter((b) => !b.closest("nav") && b.textContent.trim() !== "")
        .filter((b) => ["Select", "Upload"].includes(b.textContent.trim()))
        .map((b) => Math.round(b.getBoundingClientRect().top));
      expect(new Set(tops).size).toBeLessThanOrEqual(1);
    });
  }

  const upload = () =>
    page
      .getByRole("button", { name: "Upload", exact: true })
      .element() as HTMLElement;
  const word = () =>
    [...upload().querySelectorAll("span")].find(
      (span) => span.textContent === "Upload",
    );

  for (const width of [360, 389]) {
    it(`the_title_line_is_one_row_and_upload_an_icon_at_${String(width)}px`, async () => {
      const { element } = await openAt(width, "/", 60, 120);
      await waitFor(() => {
        expect(options().length).toBeGreaterThan(0);
        expect(upload().checkVisibility()).toBe(true);
      });
      const tabs = navEl().getBoundingClientRect();
      for (const button of controls().filter((b) => !b.closest("nav"))) {
        const box = button.getBoundingClientRect();
        expect(
          Math.abs((box.top + box.bottom) / 2 - (tabs.top + tabs.bottom) / 2),
        ).toBeLessThanOrEqual(2);
      }
      // The name stays for a screen reader, the word takes no room, and the target stays whole.
      expect(word()?.getBoundingClientRect().width).toBeLessThanOrEqual(1);
      expect(upload().querySelector("svg")).not.toBeNull();
      expect(upload().getBoundingClientRect().width).toBeGreaterThanOrEqual(44);
      expectWhole(width);
      const first = options()[0]?.getBoundingClientRect().top ?? Infinity;
      expect(first - element.getBoundingClientRect().top).toBeLessThanOrEqual(
        160,
      );
    });
  }

  it("the_albums_title_line_is_one_row_at_360px", async () => {
    await openAt(360, "/albums", 60, 120);
    const add = () =>
      controls().find((b) => b.textContent.trim() === "New album");
    await waitFor(() => {
      expect(add()).toBeDefined();
      expect(
        document.querySelector('nav[aria-label="Photos sections"] .new'),
      ).not.toBeNull();
    });
    const tabs = navEl().getBoundingClientRect();
    const box = add()?.getBoundingClientRect() ?? new DOMRect();

    expect(
      Math.abs((box.top + box.bottom) / 2 - (tabs.top + tabs.bottom) / 2),
    ).toBeLessThanOrEqual(2);
    // The plus stands for the words, which stay the button's name.
    expect(
      page.getByRole("button", { name: "New album", exact: true }).element(),
    ).toBe(add());
    expect(box.width).toBeLessThan(60);
  });

  it("upload_keeps_its_word_from_390px", async () => {
    await openAt(390);
    await waitFor(() => {
      expect(upload().checkVisibility()).toBe(true);
    });

    expect(word()?.getBoundingClientRect().width).toBeGreaterThan(20);
    expect(upload().querySelector("svg")).toBeNull();
  });

  for (const route of ["/", "/albums"]) {
    it(`a_count_of_new_albums_keeps_one_title_line_at_390px_on_${route === "/" ? "the_timeline" : "albums"}`, async () => {
      await openAt(390, route, 60, 120);
      await waitFor(() => {
        expect(
          document.querySelector('nav[aria-label="Photos sections"] .new'),
        ).not.toBeNull();
        expect(
          route === "/"
            ? options().length
            : document.body.textContent.indexOf("Album 2"),
        ).toBeGreaterThan(0);
      });
      const tabs = navEl().getBoundingClientRect();
      const wanted = route === "/" ? ["Select", "Upload"] : ["New album"];
      const beside = () =>
        controls().filter((b) => wanted.includes(b.textContent.trim()));
      await waitFor(() => {
        expect(beside().map((b) => b.textContent.trim())).toEqual(wanted);
      });

      for (const button of beside()) {
        const box = button.getBoundingClientRect();
        const offset = Math.abs(
          (box.top + box.bottom) / 2 - (tabs.top + tabs.bottom) / 2,
        );
        expect(offset).toBeLessThanOrEqual(2);
        expect(box.left).toBeGreaterThanOrEqual(tabs.right);
      }
      expectWhole(390);
    });
  }

  it("an_opened_album_has_no_tabs", async () => {
    await openAt(390, `/albums/${album(1).id.split(":").at(-1) ?? ""}`);
    await waitFor(() => {
      expect(
        document.querySelector("[data-albums-heading], .head, h1"),
      ).not.toBeNull();
    });
    await new Promise((resolve) => setTimeout(resolve, 200));

    expect(sections()).toHaveLength(0);
  });

  it("the_focus_stays_on_the_tab_that_was_chosen", async () => {
    await openAt(390);
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });

    navButton("Albums")?.focus();
    await userEvent.keyboard("{Enter}");
    // The tabs of the albums line come with their screen, which is fetched when first wanted.
    await waitFor(() => {
      expect(document.querySelector("[data-albums-heading]")).not.toBeNull();
      expect(document.activeElement).toBe(navButton("Albums"));
    });
    expect(navButton("Albums")?.getAttribute("aria-current")).toBe("page");
    navButton("Timeline")?.focus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.activeElement).toBe(navButton("Timeline"));
    });
  });

  it("switching_tabs_keeps_timeline_position", async () => {
    await openAt(390);
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    grid().scrollTop = 300;
    await waitFor(() => {
      expect(grid().scrollTop).toBe(300);
    });
    const active = grid().getAttribute("aria-activedescendant");

    await userEvent.click(page.getByRole("button", { name: "Albums" }));
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await userEvent.click(page.getByRole("button", { name: "Timeline" }));

    await waitFor(() => {
      expect(grid().getBoundingClientRect().height).toBeGreaterThan(0);
    });
    expect(grid().scrollTop).toBe(300);
    expect(grid().getAttribute("aria-activedescendant")).toBe(active);
    expect(options().length).toBeGreaterThan(0);
  });

  it("resize_across_compact_keeps_albums", async () => {
    const { requests } = await openAt(1280, "/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await userEvent.click(
      page.getByRole("button", { name: "Show more albums" }),
    );
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 4");
    });
    expect(albumRequests(requests)).toHaveLength(2);
    // The sidebar on a wide window, the three tabs on a phone.
    const narrow = () => navEl().querySelectorAll("button").length === 3;

    // Focus on the navigation moves to the same item in the other variant.
    navButton("All albums")?.focus();
    await page.viewport(390, 844);
    await waitFor(() => {
      expect(narrow()).toBe(true);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(navButton("Albums"));
    });
    expect(navButton("Albums")?.getAttribute("aria-current")).toBe("page");
    expect(navButton("Timeline")?.getAttribute("aria-current")).toBeNull();
    for (const title of ["Album 1", "Album 2", "Album 3", "Album 4"])
      expect(document.body.textContent).toContain(title);
    expect(albumRequests(requests)).toHaveLength(2);

    // Focus elsewhere stays where it was.
    const heading = document.querySelector<HTMLElement>(
      "[data-albums-heading]",
    );
    heading?.focus();
    await page.viewport(1280, 844);
    await waitFor(() => {
      expect(narrow()).toBe(false);
    });
    expect(document.activeElement).toBe(heading);
    expect(navButton("All albums")?.getAttribute("aria-current")).toBe("page");
    expect(albumRequests(requests)).toHaveLength(2);
    expect(document.body.textContent).toContain("Album 4");
  });
});

describe("Photos in German on a phone", () => {
  // Another system's fonts are a few pixels wider, so each row is held 10 px narrower than the phone.
  const byText = (label: string) =>
    [...document.querySelectorAll<HTMLButtonElement>("button")].find(
      (button) =>
        button.textContent.trim() === label && button.checkVisibility(),
    );
  const centre = (element: Element) => {
    const box = element.getBoundingClientRect();
    return box.top + box.height / 2;
  };
  async function beside(...labels: string[]) {
    await waitFor(() => {
      for (const label of labels) expect(byText(label)).toBeDefined();
    });
    const tabs = navEl().getBoundingClientRect();
    for (const label of labels) {
      const button = byText(label) as HTMLElement;
      expect(
        Math.abs(centre(button) - (tabs.top + tabs.bottom) / 2),
        label,
      ).toBeLessThanOrEqual(2);
      expect(button.getBoundingClientRect().right, label).toBeLessThanOrEqual(
        window.innerWidth,
      );
    }
  }

  it("the_timeline_title_line_is_one_row_at_390px_with_room_to_spare", async () => {
    await openAt(380, "/", 6, 0, "de");
    await beside("Auswählen", "Hochladen");
    expect(byText("Hochladen")?.querySelector("svg")).not.toBeNull();
  });

  it("select_stays_beside_the_tabs_at_320px_with_room_to_spare_where_nothing_can_be_uploaded", async () => {
    await openAt(310, "/", 6, 0, "de", false);
    await beside("Auswählen");
  });

  it("the_albums_title_line_is_one_row_at_390px", async () => {
    await openAt(380, "/albums", 6, 0, "de");
    await beside("Neues Album");
    expect(byText("Neues Album")?.getBoundingClientRect().width).toBeLessThan(
      60,
    );
  });

  it("all_five_filters_are_on_one_line_at_320px_with_room_to_spare", async () => {
    await openAt(310, "/", 6, 0, "de");
    const chips = () => [
      ...document.querySelectorAll<HTMLElement>(".filters label"),
    ];
    await waitFor(() => {
      expect(chips()).toHaveLength(5);
    });
    expect(
      new Set(
        chips().map((chip) => Math.round(chip.getBoundingClientRect().top)),
      ).size,
    ).toBe(1);
    for (const chip of chips())
      expect(chip.getBoundingClientRect().right).toBeLessThanOrEqual(310);
  });

  it.each([320, 390])(
    "the_albums_switch_is_one_row_with_the_chosen_one_in_view_at_%ipx",
    async (width) => {
      await openAt(width, "/albums", 6, 0, "de");
      const row = () => document.querySelector<HTMLElement>(".switch");
      const all = () => [
        ...(row()?.querySelectorAll<HTMLElement>("button") ?? []),
      ];
      await waitFor(() => {
        expect(all()).toHaveLength(3);
      });
      expect(
        new Set(
          all().map((button) => Math.round(button.getBoundingClientRect().top)),
        ).size,
      ).toBe(1);

      // By keyboard, to the last one, which the row brings into view.
      all()[0]?.focus();
      await userEvent.tab();
      await userEvent.tab();
      await userEvent.keyboard("{Enter}");
      await waitFor(() => {
        expect(all()[2]?.getAttribute("aria-pressed")).toBe("true");
      });
      const inView = (button: HTMLElement | undefined) => {
        const box = button?.getBoundingClientRect() ?? new DOMRect();
        const frame = row()?.getBoundingClientRect() ?? new DOMRect();
        expect(box.left).toBeGreaterThanOrEqual(frame.left - 0.5);
        expect(box.right).toBeLessThanOrEqual(frame.right + 0.5);
      };
      inView(all()[2]);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    },
  );

  // 380 is the 390 phone with its 10 px to spare.
  it.each([380, 390])(
    "the_filters_keep_their_normal_spacing_at_%ipx",
    async (width) => {
      await openAt(width, "/", 6, 0, "de");
      const chips = () => [
        ...document.querySelectorAll<HTMLElement>(".filters label"),
      ];
      await waitFor(() => {
        expect(chips()).toHaveLength(5);
      });
      const firstChip = () => {
        const [chip] = chips();
        if (!chip) throw new Error("no filter");
        return chip;
      };
      const [first, second] = chips().map((chip) =>
        chip.getBoundingClientRect(),
      );
      const step = parseFloat(
        getComputedStyle(document.documentElement).getPropertyValue(
          "--space-1",
        ),
      );
      expect((second?.left ?? 0) - (first?.right ?? 0)).toBeCloseTo(step, 0);
      expect(parseFloat(getComputedStyle(firstChip()).paddingLeft)).toBeCloseTo(
        2 * step,
        0,
      );
      expect(
        new Set(
          chips().map((chip) => Math.round(chip.getBoundingClientRect().top)),
        ).size,
      ).toBe(1);
      expect(chips()[4]?.getBoundingClientRect().right).toBeLessThanOrEqual(
        width,
      );
    },
  );

  it("the_three_import_buttons_are_one_row_at_1280px", async () => {
    await openAt(1280, "/albums", 6, 0, "de");
    await waitFor(() => {
      expect(byText("Exportierte Mediathek importieren")).toBeDefined();
    });
    await userEvent.click(
      byText("Exportierte Mediathek importieren") as HTMLElement,
    );
    const labels = ["Schließen", "ZIP-Dateien wählen", "Ordner wählen"];
    await waitFor(() => {
      for (const label of labels) expect(byText(label)).toBeDefined();
    });
    expect(
      new Set(
        labels.map((label) => Math.round(centre(byText(label) as HTMLElement))),
      ).size,
    ).toBe(1);
  });
});
