import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-${String(n).padStart(2, "0")}T10:00:00`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});
/** The photos of the month and of the album: what the note says matches what is on the page. */
const PHOTOS = 12;
const made = {
  download: "/api/photos/v1/downloads/tok",
  name: "Summer.zip",
  items: PHOTOS,
  bytes: PHOTOS * 2_600_000,
};

/** A small picture of a sunny hill, in colours that depend on `n`, so that tiles differ. */
const pictures = new Map<string, string>();
function picture(n: number): string {
  const cached = pictures.get(String(n));
  if (cached) return cached;
  const canvas = document.createElement("canvas");
  canvas.width = 300;
  canvas.height = 200;
  const paint = canvas.getContext("2d");
  if (!paint) return "";
  const hue = (n * 47) % 360;
  const sky = paint.createLinearGradient(0, 0, 0, 200);
  sky.addColorStop(0, `hsl(${String(hue)} 60% 62%)`);
  sky.addColorStop(1, `hsl(${String((hue + 40) % 360)} 70% 85%)`);
  paint.fillStyle = sky;
  paint.fillRect(0, 0, 300, 200);
  paint.fillStyle = "#fff6";
  paint.beginPath();
  paint.arc(60 + ((n * 23) % 180), 50, 22, 0, 2 * Math.PI);
  paint.fill();
  paint.fillStyle = `hsl(${String((hue + 120) % 360)} 35% 38%)`;
  paint.beginPath();
  paint.moveTo(0, 200);
  paint.lineTo(0, 140 - (n % 4) * 8);
  paint.quadraticCurveTo(150, 90 + (n % 5) * 10, 300, 150);
  paint.lineTo(300, 200);
  paint.fill();
  const url = canvas.toDataURL("image/jpeg", 0.8);
  pictures.set(String(n), url);
  return url;
}

const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
    ...init,
  });

/** What the page handed the browser as a download; the link is not followed. */
let handed: { href: string | null; download: string }[] = [];
const original = Object.getOwnPropertyDescriptor(
  HTMLAnchorElement.prototype,
  "click",
);
const mounted: (() => void)[] = [];

afterEach(async () => {
  if (original)
    Object.defineProperty(HTMLAnchorElement.prototype, "click", original);
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

async function open(route: string, width: number, height = 700): Promise<void> {
  handed = [];
  Object.defineProperty(HTMLAnchorElement.prototype, "click", {
    configurable: true,
    value(this: HTMLAnchorElement) {
      handed.push({ href: this.getAttribute("href"), download: this.download });
    },
  });
  await page.viewport(width, height);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
    session: {
      kind: "user",
      accountId: "0190aa00-0000-7000-8000-0000000000a1",
      householdId: "0190aa00-0000-7000-8000-0000000000c1",
      role: "owner",
      locale: "en-US",
    },
  });
  const items = Array.from({ length: PHOTOS }, (_, n) => tile(n + 1));
  // The real thumbnail route is not served here: give each tile a picture of its own.
  ctx.api.mediaUrl = (path: string) => {
    const found = /assets\/([^/]+)\/thumbnail/.exec(path);
    const n = found
      ? Number(/(\d+)$/.exec(decodeURIComponent(found[1] ?? ""))?.[1])
      : 0;
    return found ? picture(n) : path;
  };
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/downloads" && init?.method === "POST")
      return Promise.resolve(json(made, { status: 201 }));
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          { buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] },
          { headers: { "content-type": "application/json", etag: '"l"' } },
        ),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(
        json(
          { items },
          { headers: { "content-type": "application/json", etag: '"c"' } },
        ),
      );
    if (
      url.pathname ===
      `/api/photos/v1/albums/${ALBUM.slice(ALBUM.lastIndexOf(":") + 1)}`
    )
      return Promise.resolve(
        json({
          id: ALBUM,
          title: "Summer holiday",
          description: "",
          cover: items[0]?.id,
          sort: "taken_desc",
          revision: 1,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    if (/^\/api\/photos\/v1\/albums\/[^/]+\/assets$/.test(url.pathname))
      return Promise.resolve(json({ items, next_cursor: null }));
    return Promise.resolve(json({ items: [], next_cursor: null }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
}

/** What Download adds, the buttons around it and its note, stay inside the window. */
function fits(): void {
  const mine = document.querySelectorAll(
    '[role="toolbar"] button, .head button, [aria-live="polite"]',
  );
  expect(mine.length).toBeGreaterThan(0);
  for (const node of mine) {
    const box = node.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
  }
}

async function selectMonth(): Promise<void> {
  // Only the rows in view are drawn; the month selects all of them.
  await waitFor(() => {
    expect(document.querySelectorAll('[role="option"]').length).toBeGreaterThan(
      0,
    );
  });
  await userEvent.click(screen.getByRole("button", { name: "Select" }));
  const month = /^Select [A-Z][a-z]+ 20\d\d$/;
  if (!screen.queryByRole("button", { name: month })) {
    // A narrow bar keeps it under "More".
    await userEvent.click(await screen.findByRole("button", { name: "More" }));
    await userEvent.click(screen.getByRole("menuitem", { name: month }));
    return;
  }
  await userEvent.click(screen.getByRole("button", { name: month }));
}

const place = (node: Element): number[] => {
  const box = node.getBoundingClientRect();
  return [box.left, box.top, box.width, box.height].map(Math.round);
};

/** The album's download: its own button where there is room, else an entry of its "More". */
async function pressAlbumDownload(width: number): Promise<void> {
  if (width < 496) {
    await userEvent.click(
      await screen.findByRole("button", { name: "More album actions" }),
    );
  }
  await userEvent.click(
    await screen.findByRole(width < 496 ? "menuitem" : "button", {
      name: "Download album",
    }),
  );
}

/** Press Download and check that the note comes below every button, flush with the row's left edge, and moves none. */
async function noteMovesNothing(
  row: string,
  name = "Download",
  press = async (): Promise<void> => {
    await userEvent.click(screen.getByRole("button", { name }));
  },
): Promise<void> {
  const container = document.querySelector(row);
  if (!container) throw new Error(`no ${row}`);
  const own =
    row === ".head"
      ? ":scope > button, :scope > span > button"
      : ":scope > button";
  const buttons = () =>
    [...container.querySelectorAll(own)].filter(
      (b) => !b.closest("[data-download-note]"),
    );
  // The button is fetched when first shown, and the row is fitted again once it is there.
  await screen.findByRole("button", { name });
  await waitFor(() => {
    fits();
  });
  const before = buttons().map(place);
  expect(before.length).toBeGreaterThan(1);

  await press();
  const note = await screen.findByText(/Downloading 12 items/);

  expect(buttons().map(place)).toEqual(before);
  const box = note.getBoundingClientRect();
  expect(box.top).toBeGreaterThanOrEqual(
    Math.max(
      ...buttons().map((button) => button.getBoundingClientRect().bottom),
    ),
  );
  // On a phone the album's row reaches into the margin, and the note is set in line with the page.
  const line = note.closest("[data-download-note]");
  const inset =
    row === ".head" && line
      ? Number.parseFloat(getComputedStyle(line).paddingLeft)
      : 0;
  expect(Math.round(box.left)).toBe(
    Math.round(container.getBoundingClientRect().left + inset),
  );
  const retry = await screen.findByRole("button", {
    name: "Didn't start? Try again",
  });
  expect(retry.getBoundingClientRect().top).toBeGreaterThanOrEqual(
    Math.max(
      ...buttons().map((button) => button.getBoundingClientRect().bottom),
    ),
  );
}

describe.each([320, 414, 1280])("Download at %s px", (width) => {
  it("the_note_moves_no_button_in_the_selection_bar", async () => {
    await open("/", width);
    await selectMonth();
    await screen.findByRole("button", { name: "Download" });

    await noteMovesNothing('[role="toolbar"][aria-label="Selection"]');
  });

  it("the_note_moves_no_button_in_the_album_header", async () => {
    await open(`/albums/${encodeURIComponent(ALBUM)}`, width);
    const name = width < 496 ? "More album actions" : "Download album";
    await screen.findByRole("button", { name });

    await noteMovesNothing(".head", name, () => pressAlbumDownload(width));
  });

  it("a_selection_downloads_from_the_toolbar_and_fits", async () => {
    await open("/", width);
    await selectMonth();
    const download = await screen.findByRole("button", { name: "Download" });
    await waitFor(() => {
      fits();
    });

    await userEvent.click(download);

    await waitFor(() => {
      expect(
        handed.map((link) => [
          link.href?.endsWith(made.download),
          link.download,
        ]),
      ).toEqual([[true, made.name]]);
    });
    await expect
      .element(page.getByText(/Downloading 12 items, about 31\.2\sMB\./))
      .toBeVisible();
    fits();
  });

  it("an_album_downloads_from_its_header_and_fits", async () => {
    await open(`/albums/${encodeURIComponent(ALBUM)}`, width);
    await screen.findByRole("button", {
      name: width < 496 ? "More album actions" : "Download album",
    });
    fits();

    await pressAlbumDownload(width);

    await waitFor(() => {
      expect(handed).toHaveLength(1);
    });
    fits();
  });
});

/** The pictures for the pull request (both themes) and the guide (Day): written only on request. */
describe.runIf(import.meta.env["VITE_CAPTURE"])("The pictures", () => {
  const guide = "../../../../../../docs/images/photos-getting-started";
  const evidence = import.meta.env["VITE_EVIDENCE_DIR"] as string | undefined;

  const shot = async (
    name: string,
    theme: "light" | "dark",
    width: number,
    route: string,
    select: boolean,
  ) => {
    document.documentElement.dataset["theme"] = theme;
    document.body.style.cssText =
      "margin:0;background:var(--surface);color:var(--ink)";
    await open(route, width, 560);
    const root = document.body.firstElementChild;
    if (!(root instanceof HTMLElement)) throw new Error("nothing mounted");
    root.style.background = "var(--surface)";
    root.style.height = "560px";
    if (select) await selectMonth();
    await userEvent.click(
      await screen.findByRole("button", {
        name: select ? "Download" : "Download album",
      }),
    );
    await expect.element(page.getByText(/Downloading 12 items/)).toBeVisible();
    await Promise.all(
      document
        .getAnimations()
        .map((animation) => animation.finished.catch(() => undefined)),
    );
    if (theme === "light" && width === 720)
      await page.screenshot({
        element: root,
        path: `${guide}/${name}.png`,
      });
    if (evidence)
      await page.screenshot({
        element: root,
        path: `${evidence}/${name}-${theme === "light" ? "day" : "evening"}-${String(width)}.png`,
      });
  };

  const views = [
    ["download-selection-web", "/", true],
    ["download-album-web", `/albums/${encodeURIComponent(ALBUM)}`, false],
  ] as const;
  const cases = (["light", "dark"] as const).flatMap((theme) =>
    [720, 390].flatMap((width) =>
      views.map(
        ([name, route, select]) => [name, theme, width, route, select] as const,
      ),
    ),
  );
  it.each(cases)("%s, %s, %i px", async (name, theme, width, route, select) => {
    await shot(name, theme, width, route, select);
  });
});
