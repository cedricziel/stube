import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { mount as mountWindow } from "../../src/index.ts";
import { mount } from "../../test/mount.ts";
import {
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";

// A link's window loads its view when it first opens, which a busy runner does slowly.
const LINK_WINDOW = { timeout: 10_000 };
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.documentElement.style.removeProperty("--text-scale");
  document.body.replaceChildren();
});

it.each([
  [320, 1, "en", 0],
  [320, 2, "en", 0],
  [320, 1, "de", 0],
  [320, 2, "de", 0],
  [768, 1, "de", 0],
  [768, 2, "de", 0],
  [1280, 1, "de", 0],
  // Wider letters, the last wider than any font. The fallback font differs between computers,
  // so it may be wide already: only with normal letters the picture has its full height.
  [320, 1, "de", 0.1],
  [320, 2, "en", 0.1],
  [320, 2, "de", 0.1],
  [320, 2, "de", 0.2],
])(
  "keeps the note on a connected-drive file inside its grid row at %i px with text %i in %s, letters %f em apart",
  async (width, scale, locale, apart) => {
    await page.viewport(width, 640);
    document.documentElement.style.setProperty("--text-scale", String(scale));
    const trip = node(folderId(20), "Trip");
    const scans = [30, 31, 32, 33].map((n) =>
      node(
        fileId(n),
        `scanned invitation from the summer party ${String(n)}.pdf`,
        {
          media_type: "application/pdf",
          origin: "external",
        },
      ),
    );
    const el = document.createElement("div");
    el.style.height = "600px";
    el.style.setProperty("--type-body-tracking", `${String(apart)}em`);
    document.body.style.margin = "0";
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link", locale },
      intent: {
        kind: "open",
        objects: [{ id: trip.id, type: "files/folder" }],
      },
      api: folder(trip, scans),
    });
    const handle = await mountWindow(el, ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {
      expect(el.querySelectorAll("[data-node]")).toHaveLength(4);
    }, LINK_WINDOW);
    el.querySelector<HTMLButtonElement>(
      'button[aria-label="Show as grid"], button[aria-label="Als Raster anzeigen"]',
    )?.click();
    await waitFor(() => {
      expect(el.querySelector(".tile")).not.toBeNull();
    });

    if (import.meta.env["VITE_CAPTURE"])
      await page.screenshot({
        path: `${String(import.meta.env["VITE_CAPTURE"])}/link-note-${locale}-${String(width)}-${String(scale)}.png`,
      });
    for (const tile of el.querySelectorAll(".tile")) {
      const row = tile.closest("[role=option]")?.getBoundingClientRect();
      if (!row) throw new Error("tile outside a row");
      // Both lines of the name always show. The picture gives way, and only to wider letters.
      const name = tile.querySelector(".name");
      if (!name) throw new Error("tile without a name");
      const line = parseFloat(getComputedStyle(name).lineHeight);
      expect(name.getBoundingClientRect().height).toBeGreaterThanOrEqual(
        2 * line - 1,
      );
      const picture = tile.querySelector(".glyph")?.getBoundingClientRect();
      if (!picture) throw new Error("tile without a picture");
      if (apart < 0.2)
        expect(picture.height).toBeGreaterThanOrEqual(
          apart === 0 ? 0.75 * picture.width - 1 : 48,
        );
      expect(picture.width).toBeCloseTo(name.getBoundingClientRect().width, 0);
      for (const part of tile.children) {
        const box = part.getBoundingClientRect();
        expect(box.top).toBeGreaterThanOrEqual(row.top);
        expect(box.bottom).toBeLessThanOrEqual(row.bottom);
        expect(box.left).toBeGreaterThanOrEqual(row.left);
        expect(box.right).toBeLessThanOrEqual(row.right);
      }
    }
  },
);

it("the path of a shared folder is not covered on a small phone", async () => {
  await page.viewport(320, 640);
  const papers = node(folderId(20), "Hausunterlagen");
  const costs = node(folderId(21), "Nebenkostenabrechnungen 2026");
  const el = document.createElement("div");
  el.style.height = "600px";
  document.body.style.margin = "0";
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${costs.id}`,
    session: { kind: "link" },
    intent: {
      kind: "open",
      objects: [{ id: papers.id, type: "files/folder" }],
    },
    api: {
      ...folder(papers, [costs]),
      ...folder(costs, [node(fileId(30), "Map.pdf")], [papers]),
    },
    save: () => Promise.resolve({ saved: true }),
  });
  Object.assign(ctx.objects, { folderArchives: true });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  // The closed menu's own buttons are there too.
  const shownButtons = () =>
    [...el.querySelectorAll(".bar button")].filter((one) =>
      one.checkVisibility(),
    );
  await waitFor(() => {
    expect(el.querySelectorAll("header nav li")).toHaveLength(2);
    expect(shownButtons()).toHaveLength(3);
  }, LINK_WINDOW);
  const buttons = shownButtons().map((one) => one.getBoundingClientRect());
  for (const crumb of el.querySelectorAll("header nav li > :last-child")) {
    const box = crumb.getBoundingClientRect();
    expect(box.right).toBeLessThanOrEqual(310);
    for (const button of buttons)
      expect(box.bottom).toBeLessThanOrEqual(button.top);
  }
});

it.each([
  [390, ["Name"]],
  [1000, ["Name", "Modified", "Size"]],
])(
  "the headings of a shared folder at %i px are the ones with a column",
  async (width, wanted) => {
    await page.viewport(width, 640);
    const trip = node(folderId(20), "Trip");
    const el = document.createElement("div");
    el.style.height = "600px";
    document.body.style.margin = "0";
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: trip.id, type: "files/folder" }],
      },
      api: folder(trip, [node(fileId(30), "Map.pdf")]),
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {
      expect(el.querySelectorAll("[data-node]")).toHaveLength(1);
    }, LINK_WINDOW);
    const seen = (selector: string) =>
      [...el.querySelectorAll<HTMLElement>(selector)].filter((one) =>
        one.checkVisibility(),
      );
    expect(seen(".header button").map((one) => one.textContent.trim())).toEqual(
      wanted,
    );
    expect(seen('button[aria-label="More"]')).toHaveLength(width < 560 ? 1 : 0);
    // The name and one cell for each other heading.
    expect(seen(".row .title, .row .meta")).toHaveLength(wanted.length);
    if (import.meta.env["VITE_CAPTURE"])
      await page.screenshot({
        path: `${String(import.meta.env["VITE_CAPTURE"])}/link-${String(width)}.png`,
      });
  },
);
