import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";
import { mount } from "../../test/mount.ts";
// The app loads this when a place is first shown, which on a busy machine can outlast the
// wait for its rows.
import "../../src/PlaceList.svelte";
import { largeText } from "../../../../../../web/packages/ui/test/large-text.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  document.body.removeAttribute("style");
  document.documentElement.removeAttribute("style");
});

const TRIPS = node(folderId(3), "Trips");
const PARTY = node(fileId(9), "Summer party in the garden.jpg", {
  size: 4_800_000,
});

async function open(width: number, fields: object): Promise<HTMLElement> {
  await page.viewport(width, 844);
  document.body.style.cssText = "margin: 0; font: var(--type-body)";
  largeText();
  const el = document.createElement("div");
  el.style.height = "800px";
  document.body.append(el);
  const handle = mount(el, filesContext(fields));
  cleanup.push(() => handle.unmount());
  return el;
}

/** Every line of words is inside its own row. */
async function apart(el: HTMLElement, lines: string): Promise<void> {
  await waitFor(() => {
    const options = [...el.querySelectorAll("[role=option]")];
    expect(options.length).toBeGreaterThan(1);
    for (const option of options) {
      const row = option.getBoundingClientRect();
      const shown = [...option.querySelectorAll<HTMLElement>(lines)].filter(
        (line) => line.checkVisibility(),
      );
      expect(shown.length).toBeGreaterThan(0);
      for (const line of shown) {
        const { top, bottom } = line.getBoundingClientRect();
        expect(top).toBeGreaterThanOrEqual(row.top);
        expect(bottom).toBeLessThanOrEqual(row.bottom);
      }
    }
  });
}

const HOME_FOLDER = {
  route: `/folder/${HOME}`,
  api: { ...SPACES, ...folder(node(HOME, ""), [TRIPS, PARTY]) },
};

it.each([320, 1280])(
  "large_text_keeps_the_rows_of_a_folder_apart_at_%i_px",
  async (width) => {
    await apart(await open(width, HOME_FOLDER), ".name, .under, .meta");
  },
);

it("large_text_keeps_the_tiles_of_a_folder_apart", async () => {
  const el = await open(390, HOME_FOLDER);
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Show as grid" }).click();
  await waitFor(() => {
    expect(el.querySelector(".tile")).not.toBeNull();
  });
  await apart(el, ".glyph, .name");
  // The name has room for its two lines.
  const name = el.querySelector(`[data-node="${PARTY.id}"] .name`);
  if (!name) throw new Error("no name");
  const line = Number.parseFloat(getComputedStyle(name).lineHeight);
  expect(name.getBoundingClientRect().height).toBeGreaterThan(1.9 * line);
});

it("large_text_keeps_the_rows_of_the_trash_apart", async () => {
  const el = await open(320, {
    route: "/trash/sp_family",
    api: {
      ...SPACES,
      "GET /api/files/v1/spaces/sp_family/trash?limit=200": {
        items: [TRIPS, PARTY].map((item) => ({
          ...item,
          original_path: `Projects/${item.name}`,
          trashed_at: "2026-12-01T09:00:00Z",
          trashed_by: "stube:core:account:0190aa00-0000-7000-8000-000000000009",
          purge_at: "2026-12-31T09:00:00Z",
        })),
        next_cursor: null,
      },
    },
  });
  await apart(el, ".name, .detail");
});
