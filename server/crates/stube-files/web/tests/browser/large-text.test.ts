import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import {
  FAMILY,
  HOME,
  SPACES,
  SPACES_PATH,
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

/** A shared folder with more files than a phone shows, and a sentence and a count below them. */
async function openLong(
  scale: number,
  root = FAMILY,
  sharing: Promise<void> = Promise.resolve(),
) {
  await page.viewport(320, 640);
  document.body.style.cssText = "margin: 0; font: var(--type-body)";
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  const box = document.createElement("div");
  box.style.cssText =
    "display: grid; grid-template-rows: minmax(0, 1fr); height: 560px";
  const el = document.createElement("div");
  box.append(el);
  document.body.append(box);
  const files = Array.from({ length: 12 }, (_, n) =>
    node(fileId(n + 1), `File ${String(n + 1).padStart(2, "0")}.txt`),
  );
  const handle = mount(
    el,
    filesContext({
      route: `/folder/${root}`,
      api: {
        ...SPACES,
        ...(root === FAMILY && {
          [SPACES_PATH]: {
            items: [
              {
                id: "sp_family",
                kind: "shared",
                name: "Family",
                root: FAMILY,
                state: "s1",
                audience: "everyone",
              },
            ],
          },
        }),
        ...folder(node(root, ""), files),
        "POST /api/v1/authz/check": () =>
          sharing.then(() => Response.json({ allowed: root === HOME })),
      },
    }),
  );
  cleanup.push(() => handle.unmount());
  const part = (selector: string) =>
    waitFor(() => {
      const found = el.querySelector<HTMLElement>(selector);
      if (!found) throw new Error(`no ${selector}`);
      return found;
    });
  const count = await part("[data-summary]");
  await part("[role=option]");
  const edge = el.getBoundingClientRect().bottom;
  return {
    list: await part("[role=listbox]"),
    main: await part(".main"),
    bar: await part(".bar"),
    line: () => part("[data-shared-line]"),
    count,
    edge,
    top: el.getBoundingClientRect().top,
    bottom: (of: HTMLElement) => of.getBoundingClientRect().bottom,
  };
}

it("large_text_on_a_phone_gives_the_list_the_room_of_the_lines_below_it", async () => {
  const { list, main, count, edge, bottom, ...rest } = await openLong(2);
  const line = await rest.line();
  await waitFor(() => {
    expect(bottom(list)).toBeCloseTo(edge, 0);
  });
  // They come after the end of the list, one below the other.
  main.scrollTop = main.scrollHeight;
  expect(bottom(count)).toBeLessThanOrEqual(edge + 1);
  expect(bottom(line)).toBeLessThanOrEqual(
    count.getBoundingClientRect().top + 1,
  );
  expect(bottom(list)).toBeLessThanOrEqual(
    line.getBoundingClientRect().top + 1,
  );
  expect(main.scrollWidth).toBe(main.clientWidth);
});

it("large_text_lets_the_keys_reach_the_lines_below_the_list", async () => {
  const { list, bar, count, edge, top, bottom, ...rest } = await openLong(2);
  await rest.line();
  await waitFor(() => {
    expect(bottom(count)).toBeGreaterThan(edge);
  });
  list.focus();
  await userEvent.keyboard("{End}");
  await waitFor(() => {
    expect(bottom(count)).toBeLessThanOrEqual(edge + 1);
  });
  await userEvent.keyboard("{ArrowUp}");
  await waitFor(() => {
    expect(bar.getBoundingClientRect().top).toBe(top);
  });
});

it.each([
  ["keeps_the_end_in_view_at_the_end", "{End}", true],
  ["moves_nothing_elsewhere", "{End}{ArrowUp}", false],
])(
  "large_text_and_a_late_word_on_who_can_see_it_%s",
  async (_, keys, follows) => {
    let answer: () => void = () => undefined;
    const held = new Promise<void>((done) => (answer = done));
    const { list, main, count, edge, bottom, ...rest } = await openLong(
      2,
      FAMILY,
      held,
    );
    await waitFor(() => {
      expect(main.classList).toContain("past");
    });
    list.focus();
    await userEvent.keyboard(keys);
    await waitFor(() => {
      expect(
        list.querySelector(
          `#${CSS.escape(list.getAttribute("aria-activedescendant") ?? "none")}`,
        )?.ariaPosInSet,
      ).toBe(follows ? "12" : "11");
    });
    // The pane follows the keys a frame later.
    for (let frame = 0; frame < 2; frame += 1)
      await new Promise((done) => requestAnimationFrame(done));
    expect(bottom(count)).toBeLessThanOrEqual(edge + 1);

    answer();
    await rest.line();
    await new Promise((done) => requestAnimationFrame(done));

    if (follows) expect(bottom(count)).toBeLessThanOrEqual(edge + 1);
    else expect(main.scrollTop).toBe(0);
  },
);

it("large_text_keeps_the_actions_of_a_selection_in_view", async () => {
  const { list, count, edge, bottom } = await openLong(2, HOME);
  list.focus();
  await userEvent.keyboard(" ");
  const move = page.getByRole("button", { name: /^Move/ });
  await expect.element(move).toBeVisible();
  const at = move.element().getBoundingClientRect();
  expect(at.bottom).toBeLessThanOrEqual(edge);
  expect(bottom(count)).toBeLessThanOrEqual(edge);
});

it("the_lines_below_the_list_stay_in_view_at_the_usual_size", async () => {
  const { list, count, edge, bottom, ...rest } = await openLong(1);
  const line = await rest.line();
  expect(bottom(count)).toBeLessThanOrEqual(edge);
  expect(bottom(line)).toBeLessThanOrEqual(count.getBoundingClientRect().top);
  expect(bottom(list)).toBeLessThanOrEqual(line.getBoundingClientRect().top);
});
