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
  taken_local: `2026-07-1${String(n)}T10:00:00`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});
const made = {
  download: "/api/photos/v1/downloads/tok",
  name: "Summer.zip",
  items: 223,
  bytes: 1_800_000_000,
};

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
  const items = [tile(1), tile(2), tile(3)];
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
  await waitFor(() => {
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
  });
  await userEvent.click(screen.getByRole("button", { name: "Select" }));
  await userEvent.click(
    screen.getByRole("button", { name: /^Select [A-Z][a-z]+ 20\d\d$/ }),
  );
}

describe.each([320, 414, 1280])("Download at %s px", (width) => {
  it("a_selection_downloads_from_the_toolbar_and_fits", async () => {
    await open("/", width);
    await selectMonth();
    const download = await screen.findByRole("button", { name: "Download" });
    fits();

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
      .element(page.getByText(/Downloading 223 items, about 1\.8 GB\./))
      .toBeVisible();
    fits();
  });

  it("an_album_downloads_from_its_header_and_fits", async () => {
    await open(`/albums/${encodeURIComponent(ALBUM)}`, width);
    const download = await screen.findByRole("button", { name: "Download" });
    fits();

    await userEvent.click(download);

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
    if (select) await selectMonth();
    await userEvent.click(
      await screen.findByRole("button", { name: "Download" }),
    );
    await expect.element(page.getByText(/Downloading 223 items/)).toBeVisible();
    await Promise.all(
      document
        .getAnimations()
        .map((animation) => animation.finished.catch(() => undefined)),
    );
    if (theme === "light" && width === 720)
      await page.screenshot({
        element: document.body,
        path: `${guide}/${name}.png`,
      });
    if (evidence)
      await page.screenshot({
        element: document.body,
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
