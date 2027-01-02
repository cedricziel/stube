import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { largeText } from "../../../../../../web/packages/ui/test/large-text.ts";

const tile = (n: number, kind: "photo" | "video") => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind,
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});
const ITEMS = [tile(1, "photo"), tile(2, "video"), tile(3, "photo")];

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  document.documentElement.removeAttribute("style");
  await page.viewport(414, 896);
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A member with a home space, in a household with faces: four sections and every button. */
async function openAt(width: number, locale = "de", route = "/") {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
    session: { kind: "user", role: "member", locale },
  });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    const kind = url.searchParams.get("kind");
    const shown = ITEMS.filter((item) => !kind || item.kind === kind);
    if (url.pathname === "/api/photos/v1/status")
      return Promise.resolve(
        json({ intelligence: { faces: { enabled: true } } }, '"s"'),
      );
    if (url.pathname === "/api/files/v1/spaces")
      return Promise.resolve(
        json(
          {
            items: [{ id: "s1", kind: "home", root: "stube:files:folder:f1" }],
          },
          '"h"',
        ),
      );
    if (url.pathname === "/api/v1/me/households")
      return Promise.resolve(
        json({ items: [{ id: "h1", current: true }] }, '"o"'),
      );
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(json({ items: [], next_cursor: null }, '"a"'));
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          {
            buckets: [
              {
                key: "2026-07",
                count: shown.length,
                etag: `"b-${kind ?? "all"}"`,
              },
            ],
          },
          `"l-${kind ?? "all"}"`,
        ),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items: shown }, `"c-${kind ?? "all"}"`));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(options().length).toBeGreaterThan(0);
    if (width <= 720) expect(sectionButtons()).toHaveLength(4);
    if (locale === "de") expect(upload()).toBeDefined();
  });
  await document.fonts.ready;
  return ctx;
}

const options = () => [
  ...document.querySelectorAll<HTMLElement>('[role="option"]'),
];
const header = () => {
  const found = document.querySelector<HTMLElement>("header.topbar");
  if (!found) throw new Error("expected the header");
  return found;
};
const sectionButtons = () => [
  ...document.querySelectorAll<HTMLElement>("nav[data-photos-sections] button"),
];
/** What a person sees as a button above the photos. */
const controls = () =>
  [...header().querySelectorAll<HTMLElement>("button, .chips label")].filter(
    (button) =>
      button.checkVisibility({ visibilityProperty: true }) &&
      !button.closest("[popover]"),
  );
const rows = () =>
  new Set(
    controls().map((button) => {
      const box = button.getBoundingClientRect();
      return Math.round((box.top + box.height / 2) / 12);
    }),
  ).size;
const named = (name: string) =>
  controls().find(
    (button) => (button.ariaLabel ?? button.textContent.trim()) === name,
  );
const upload = () => named("Hochladen") ?? named("Upload");
const filter = () =>
  screen.getByRole<HTMLButtonElement>("button", { name: "Filter" });
const firstTileTop = () => options()[0]?.getBoundingClientRect().top ?? -1;
const inside = (width: number) => {
  for (const button of controls()) {
    const box = button.getBoundingClientRect();
    expect(box.left, button.textContent).toBeGreaterThanOrEqual(0);
    expect(box.right, button.textContent).toBeLessThanOrEqual(width);
  }
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
};
const radio = (name: string) =>
  screen.getByRole<HTMLInputElement>("radio", { name });
const item = (name: string) => screen.getByRole("menuitemradio", { name });
const items = () => screen.queryAllByRole("menuitemradio");
const chip = (name: string) => named(`${name} – Filter entfernen`);

describe("the bar of Photos on a narrow page", () => {
  it.each([320, 390])(
    "stands in two rows of buttons above the first picture at %i px",
    async (width) => {
      await openAt(width);

      expect(rows()).toBe(2);
      expect(named("Auswählen")).toBeDefined();
      expect(upload()).toBeDefined();
      inside(width);
    },
  );

  it("stays in two rows with Verdana at 320 px and a filter on", async () => {
    document.documentElement.style.setProperty(
      "--font-sans",
      'Verdana, "DejaVu Sans"',
    );
    await openAt(320, "de", "/?view=favourites");

    expect(chip("Favoriten")).toBeDefined();
    const widths = controls().map(
      (b) =>
        `${b.textContent.trim()}:${String(Math.round(b.getBoundingClientRect().width))}`,
    );
    expect(rows(), widths.join(" ")).toBe(2);
    inside(320);
  });

  it("shows the sections as the shared bar does elsewhere", async () => {
    await openAt(390);

    const tops = sectionButtons().map((button) =>
      Math.round(button.getBoundingClientRect().top),
    );
    expect(new Set(tops).size).toBe(1);
    const step = parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue("--space-2"),
    );
    for (const button of sectionButtons())
      expect(parseFloat(getComputedStyle(button).paddingLeft)).toBe(step);
  });

  it("keeps the filters behind one button and the photos where they are", async () => {
    await openAt(320);
    const top = firstTileTop();
    expect(screen.queryByRole("radio")).toBeNull();

    await userEvent.click(filter());
    await waitFor(() => {
      expect(document.activeElement).toBe(item("Alle"));
    });
    expect(items().map((entry) => entry.textContent.trim())).toEqual([
      "Alle",
      "Fotos",
      "Videos",
      "Favoriten",
      "Archiv",
    ]);
    expect(items().map((entry) => entry.getAttribute("aria-checked"))).toEqual([
      "true",
      "false",
      "false",
      "false",
      "false",
    ]);
    expect(firstTileTop()).toBe(top);

    await userEvent.click(item("Videos"));
    await waitFor(() => {
      expect(options()).toHaveLength(1);
      expect(items()).toHaveLength(0);
    });
    expect(chip("Videos")?.textContent.trim()).toBe("Videos");
    expect(document.activeElement).toBe(filter());
    expect(firstTileTop()).toBe(top);
    expect(rows()).toBe(2);
    inside(320);

    const remove = chip("Videos");
    if (!remove) throw new Error("no filter to remove");
    await userEvent.click(remove);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    expect(chip("Videos")).toBeUndefined();
    expect(document.activeElement).toBe(filter());
  });

  it("chooses by keyboard", async () => {
    await openAt(390, "de", "/?kind=photo");

    filter().focus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.activeElement).toBe(item("Alle"));
    });
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    expect(chip("Videos")).toBeDefined();
    expect(items()).toHaveLength(0);
    expect(document.activeElement).toBe(filter());
  });

  it("is walked in reading order", async () => {
    await openAt(390, "de", "/?kind=video");

    sectionButtons()[3]?.focus();
    const reached: string[] = [];
    for (let step = 0; step < 4; step += 1) {
      await userEvent.tab();
      const active = document.activeElement as HTMLElement;
      reached.push(active.ariaLabel ?? active.textContent.trim());
    }
    expect(reached).toEqual([
      "Filter",
      "Videos – Filter entfernen",
      "Auswählen",
      "Hochladen",
    ]);
  });

  it.each([320, 390])(
    "keeps everything on the page at %i px with double text",
    async (width) => {
      document.documentElement.style.setProperty(
        "--font-sans",
        'Verdana, "DejaVu Sans"',
      );
      largeText();
      await openAt(width, "de", "/?view=favourites");

      expect(chip("Favoriten")).toBeDefined();
      inside(width);
      await userEvent.click(filter());
      await waitFor(() => item("Alle"));
      for (const entry of items()) {
        const box = entry.getBoundingClientRect();
        expect(box.left).toBeGreaterThanOrEqual(0);
        expect(box.right).toBeLessThanOrEqual(width);
      }
    },
  );

  it("keeps the chips in a wide window", async () => {
    await openAt(1280);

    expect(screen.queryByRole("button", { name: "Filter" })).toBeNull();
    expect(radio("Alle").checkVisibility()).toBe(true);
  });
});
