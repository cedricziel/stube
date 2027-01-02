import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const id = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const tile = (n: number, motion: boolean, kind = "photo") => ({
  id: id(n),
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind,
  duration_ms: kind === "video" ? 500 : null,
  has_motion: motion,
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

const mounted: (() => void)[] = [];
const urls: string[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
  document.body.replaceChildren();
  document.documentElement.style.fontSize = "";
  await page.viewport(414, 896);
});

/** A solid-colour PNG, as an object URL, so every photo has a preview that decodes. */
async function png(): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = 80;
  canvas.height = 60;
  const paint = canvas.getContext("2d");
  if (!paint) throw new Error("no canvas");
  paint.fillStyle = "#c33";
  paint.fillRect(0, 0, 80, 60);
  const blob = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob(resolve, "image/png");
  });
  if (!blob) throw new Error("no blob");
  const url = URL.createObjectURL(blob);
  urls.push(url);
  return url;
}

/** The owner's timeline over three photos, the viewer open on the middle one. */
async function openViewer(width: number, motion: boolean, kind = "photo") {
  await page.viewport(width, 844);
  const preview = await png();
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) =>
    new URL(path, location.origin).pathname.includes("/thumbnail/")
      ? preview
      : `/__missing__${path}`;
  let items = [1, 2, 3].map((n) => tile(n, motion, kind));
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    if (pathname === "/api/photos/v1/assets/state") {
      items = items.filter((item) => item.id !== id(2));
      return Promise.resolve(
        json({ results: [{ id: id(2), status: "updated" }] }),
      );
    }
    if (pathname === "/api/photos/v1/timeline/buckets") {
      const count = items.length;
      return Promise.resolve(
        json({
          buckets: [{ key: "2026-07", count, etag: `"b${String(count)}"` }],
        }),
      );
    }
    if (pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items }));
    return Promise.resolve(json({ items: [], next_cursor: null }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  await waitFor(() => {
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
  });
  const list = document.querySelector<HTMLElement>('[role="listbox"]');
  list?.focus();
  await userEvent.keyboard("{ArrowRight}{ArrowRight}{Enter}");
  await waitFor(() => {
    expect(document.querySelector("dialog.fullscreen[open]")).not.toBeNull();
  });
}

const dialog = () => {
  const found = document.querySelector<HTMLElement>("dialog.fullscreen[open]");
  if (!found) throw new Error("no viewer");
  return found;
};
const controls = () => [
  ...dialog().querySelectorAll<HTMLElement>(
    ".head button, .nav, .actions button",
  ),
];
const name = (el: Element) =>
  el.getAttribute("aria-label") ?? el.textContent.trim();
const SLACK = 0.5;

/** The tools for an owner of a photo that shows all of them. */
const TOOLS = [
  "Info",
  "Play Live Photo",
  "Zoom",
  "Favourite",
  "Archive",
  "Add to album",
  "Download original",
];
const STEPS = ["Previous photo", "Next photo"];
/** Every control in the order of the keyboard: a wide viewer has the tools beside the title. */
const every = (width: number) =>
  width > 720 ? [...TOOLS, "Close", ...STEPS] : ["Close", ...STEPS, ...TOOLS];

describe.each([500, 1280])("The viewer's controls at %i px", (width) => {
  it.each([
    ["an_ordinary_photo", false],
    ["a_live_photo", true],
  ])(
    "%s_shows_every_control_inside_the_dialog_without_overlap",
    async (_name, motion) => {
      await openViewer(width, motion);
      await waitFor(() => {
        expect(controls().map(name)).toEqual(
          every(width)
            .filter((label) => motion || label !== "Play Live Photo")
            .map((label) =>
              motion && label === "Download original"
                ? "Download original and motion"
                : label,
            ),
        );
      });
      const box = dialog().getBoundingClientRect();
      // A control keeps the size the design gives it; a row that is too narrow wraps, it does not squeeze.
      const control = Number.parseFloat(
        getComputedStyle(document.documentElement).getPropertyValue(
          "--control-md",
        ),
      );
      expect(control).toBeGreaterThan(0);
      const rects = controls().map((el) => ({
        label: name(el),
        rect: el.getBoundingClientRect(),
      }));

      for (const { label, rect } of rects) {
        expect(rect.width, `${label} has a size`).toBeGreaterThan(0);
        expect(rect.height, `${label} has a size`).toBeGreaterThan(0);
        expect(
          rect.width,
          `${label} keeps its own width`,
        ).toBeGreaterThanOrEqual(control - SLACK);
        expect(
          rect.height,
          `${label} keeps its own height`,
        ).toBeGreaterThanOrEqual(control - SLACK);
        expect(
          rect.left,
          `${label} is inside the window (left)`,
        ).toBeGreaterThanOrEqual(-SLACK);
        expect(
          rect.right,
          `${label} is inside the window (right)`,
        ).toBeLessThanOrEqual(window.innerWidth + SLACK);
        expect(
          rect.top,
          `${label} is inside the window (top)`,
        ).toBeGreaterThanOrEqual(-SLACK);
        expect(
          rect.bottom,
          `${label} is inside the window (bottom)`,
        ).toBeLessThanOrEqual(window.innerHeight + SLACK);
        expect(
          rect.left,
          `${label} is inside the dialog (left)`,
        ).toBeGreaterThanOrEqual(box.left - SLACK);
        expect(
          rect.right,
          `${label} is inside the dialog (right)`,
        ).toBeLessThanOrEqual(box.right + SLACK);
        expect(
          rect.bottom,
          `${label} is inside the dialog (bottom)`,
        ).toBeLessThanOrEqual(box.bottom + SLACK);
      }
      for (const [index, one] of rects.entries()) {
        for (const other of rects.slice(index + 1)) {
          const apart =
            one.rect.right <= other.rect.left + SLACK ||
            other.rect.right <= one.rect.left + SLACK ||
            one.rect.bottom <= other.rect.top + SLACK ||
            other.rect.bottom <= one.rect.top + SLACK;
          expect(apart, `${one.label} and ${other.label} do not overlap`).toBe(
            true,
          );
        }
      }
    },
  );

  it.each([
    ["an_ordinary_photo", false],
    ["a_live_photo", true],
  ])(
    "%s_has_every_control_in_tab_order_and_under_the_pointer",
    async (_name, motion) => {
      await openViewer(width, motion);
      await waitFor(() => {
        expect(controls().length).toBe(motion ? 10 : 9);
      });
      const all = controls();
      const [first] = all;
      first?.focus();

      for (const [index, el] of all.entries()) {
        if (index > 0) await userEvent.tab();
        expect(
          document.activeElement,
          `Tab reaches ${name(el)} in DOM order`,
        ).toBe(el);
        const rect = el.getBoundingClientRect();
        const top = document.elementFromPoint(
          rect.left + rect.width / 2,
          rect.top + rect.height / 2,
        );
        expect(el.contains(top), `${name(el)} is under its own centre`).toBe(
          true,
        );
      }
    },
  );
});

const row = () => [
  ...dialog().querySelectorAll<HTMLElement>(
    ".viewer-actions button:not([role='menuitem'])",
  ),
];
const more = () => {
  const found = row().find((el) => name(el) === "More");
  if (!found) throw new Error("no More");
  return found;
};
const entries = () => [
  ...dialog().querySelectorAll<HTMLElement>("[role='menuitem']"),
];

describe.each([320, 375, 390])("The viewer's one row at %i px", (width) => {
  it.each([
    [
      "an_ordinary_photo",
      false,
      ["Info", "Favourite", "More"],
      ["Download original", "Add to album", "Zoom", "Archive"],
    ],
    [
      "a_live_photo",
      true,
      ["Play Live Photo", "Favourite", "More"],
      [
        "Download original and motion",
        "Info",
        "Add to album",
        "Zoom",
        "Archive",
      ],
    ],
  ])(
    "%s_keeps_every_action_in_one_row_or_behind_more",
    async (_name, motion, shown, behind) => {
      await openViewer(width, motion);
      await waitFor(() => {
        expect(row().map(name)).toEqual(shown);
      });
      expect(
        new Set(row().map((el) => Math.round(el.getBoundingClientRect().top))),
      ).toHaveProperty("size", 1);
      await userEvent.click(more());
      expect(entries().map(name)).toEqual(behind);
      const menu = dialog().querySelector("[role='menu']");
      const box = menu?.getBoundingClientRect();
      expect(box?.left).toBeGreaterThanOrEqual(8);
      expect(box?.right).toBeLessThanOrEqual(width - 8);
    },
  );
});

it("more_stays_in_the_window_with_text_twice_as_large", async () => {
  document.documentElement.style.fontSize = "32px";
  await openViewer(320, false);
  await waitFor(() => {
    expect(row().map(name)).toContain("More");
  });
  await userEvent.click(more());
  const box = dialog().querySelector("[role='menu']")?.getBoundingClientRect();
  expect(box?.left).toBeGreaterThanOrEqual(8);
  expect(box?.right).toBeLessThanOrEqual(312);
  expect(box?.top).toBeGreaterThanOrEqual(0);
  expect(box?.bottom).toBeLessThanOrEqual(window.innerHeight);
});

it("a_video_keeps_its_own_actions_in_one_row_or_behind_more", async () => {
  await openViewer(320, false, "video");
  await waitFor(() => {
    expect(row().map(name)).toEqual(["Info", "Favourite", "More"]);
  });
  expect(
    new Set(row().map((el) => Math.round(el.getBoundingClientRect().top))).size,
  ).toBe(1);
  await userEvent.click(more());
  expect(entries().map(name)).toEqual([
    "Download original",
    "Add to album",
    "Archive",
  ]);
});

it("no_action_is_missing_at_any_width", async () => {
  await openViewer(320, true);
  const all = [
    "Add to album",
    "Archive",
    "Download original and motion",
    "Favourite",
    "Info",
    "Play Live Photo",
    "Zoom",
  ];
  for (let width = 320; width <= 1280; width += 40) {
    await page.viewport(width, 844);
    await waitFor(() => {
      const found = [...row(), ...entries()]
        .filter((el) => name(el) !== "More")
        .map(name);
      expect(found.sort(), `at ${String(width)} px`).toEqual(all);
      const tops = row().map((el) =>
        Math.round(el.getBoundingClientRect().top),
      );
      expect(new Set(tops).size, `rows at ${String(width)} px`).toBe(1);
    });
  }
});

it("the_focus_is_back_on_more_after_the_album_picker_closes", async () => {
  await openViewer(320, false);
  await waitFor(() => {
    expect(row().map(name)).toContain("More");
  });
  more().focus();
  await userEvent.keyboard("{Enter}");
  const add = entries().find((el) => name(el) === "Add to album");
  if (!add) throw new Error("no Add to album");
  await waitFor(() => {
    expect(document.activeElement).toBe(entries()[0]);
  });
  await userEvent.click(add);
  await waitFor(() => {
    expect(document.querySelectorAll("dialog[open]")).toHaveLength(2);
  });
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(document.querySelectorAll("dialog[open]")).toHaveLength(1);
    expect(document.activeElement).toBe(more());
  });
});

it.each([
  ["the_archive_button", 1280, "Archive"],
  ["more", 320, "More"],
])(
  "the_focus_is_on_the_viewer_after_archiving_with_%s",
  async (_name, width, control) => {
    await openViewer(width, false);
    await waitFor(() => {
      expect(row().map(name)).toContain(control);
    });
    const button = row().find((el) => name(el) === control);
    button?.focus();
    await userEvent.keyboard("{Enter}");
    if (control === "More") {
      await waitFor(() => {
        expect(document.activeElement).toBe(entries()[0]);
      });
      await userEvent.keyboard("{End}{Enter}");
    }
    await waitFor(() => {
      expect(dialog().textContent).toContain("2 of 2 loaded");
    });
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(document.activeElement).toBe(dialog());
  },
);
