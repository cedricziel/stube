import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import type { FileNode } from "../../src/api.ts";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";

const ROOT = node(HOME, "");
const PARENT = node(folderId(2), "Household paperwork");
const HERE = node(folderId(3), "Insurance");
const NOTE = node(fileId(9), "claim.md", { media_type: "text/markdown" });
const NOTES_MODULE = {
  id: "notes",
  version: "0.1.0",
  surface: {
    nav: { name: "Notes", icon: "notes" },
    routes: ["/notes/file/{id}"],
    open_with: [{ mime: "text/*", route: "/notes/file/{id}" }],
    share_targets: [],
  },
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  document.documentElement.removeAttribute("style");
});

/** A folder two levels down with a Markdown file selected, the most the toolbar ever holds. */
async function open(width: number, height = 700, more: FileNode[] = []) {
  await page.viewport(width, height);
  const box = document.createElement("div");
  box.style.cssText =
    "display: grid; grid-template-rows: minmax(0, 1fr); height: 100vh";
  const el = document.createElement("div");
  box.append(el);
  document.body.replaceChildren(box);
  document.body.style.margin = "0";
  const ctx = filesContext({
    route: `/folder/${HERE.id}`,
    api: {
      ...SPACES,
      ...folder(HERE, [NOTE, ...more], [ROOT, PARENT]),
      "GET /api/v1/household/modules": {
        items: [{ ...NOTES_MODULE, enabled: true, protocols: [] }],
      },
      "GET /api/v1/ui/manifest": {
        modules: [{ ...NOTES_MODULE, authorized: true, bundle: {} }],
      },
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const row = await waitFor(() => {
    const found = el.querySelector<HTMLElement>(`[data-node="${NOTE.id}"]`);
    if (!found) throw new Error("no rows");
    return found;
  });
  await userEvent.click(row);
  await waitFor(() => {
    expect(row.closest("[role=option]")?.getAttribute("aria-selected")).toBe(
      "true",
    );
  });
  return el;
}

const button = (el: HTMLElement, name: string): HTMLButtonElement | undefined =>
  [...el.querySelectorAll<HTMLButtonElement>(".bar button")].find(
    (b) =>
      (b.getAttribute("aria-label") ?? b.textContent).trim() === name &&
      b.checkVisibility(),
  );

/** Everything in the toolbar is inside its pane, and the folder's name is on screen. */
async function fits(el: HTMLElement): Promise<void> {
  await waitFor(() => {
    const bar = el.querySelector<HTMLElement>("header.bar");
    if (!bar) throw new Error("no toolbar");
    const pane = bar.getBoundingClientRect();
    expect(pane.right).toBeLessThanOrEqual(window.innerWidth);
    const buttons = [...bar.querySelectorAll("button")].filter(
      (b) => b.checkVisibility() && !b.closest(".trail"),
    );
    expect(buttons.length).toBeGreaterThan(1);
    for (const each of buttons) {
      const box = each.getBoundingClientRect();
      const label = each.getAttribute("aria-label") ?? each.textContent;
      expect(box.left, label).toBeGreaterThanOrEqual(pane.left);
      expect(box.right, label).toBeLessThanOrEqual(pane.right);
      expect(box.height, `${label} on one line`).toBeLessThan(48);
    }
    const name = bar.querySelector<HTMLElement>('[aria-current="page"]');
    const trail = bar.querySelector<HTMLElement>(".trail");
    if (!name || !trail) throw new Error("no breadcrumb");
    const box = name.getBoundingClientRect();
    const view = trail.getBoundingClientRect();
    const shown =
      Math.min(box.right, view.right) - Math.max(box.left, view.left);
    expect(shown, "the folder's name").toBeGreaterThanOrEqual(box.width - 1);
  });
}

/** The selected note's "Open with" is on screen, or in More. */
function opensWith(el: HTMLElement): void {
  const direct = [
    ...el.querySelectorAll<HTMLButtonElement>(".main button"),
  ].find((b) => b.textContent.trim() === "Open with" && b.checkVisibility());
  if (!direct) {
    expect(
      el.querySelector('[role=menu][aria-label="More"]')?.textContent,
    ).toContain("Open with Notes");
    return;
  }
  const box = direct.getBoundingClientRect();
  expect(box.right).toBeLessThanOrEqual(window.innerWidth);
  expect(box.bottom).toBeLessThanOrEqual(window.innerHeight);
}

async function openDetails(el: HTMLElement): Promise<void> {
  const direct = button(el, "Details");
  if (direct) await userEvent.click(direct);
  else {
    await userEvent.click(button(el, "More") as HTMLElement);
    await userEvent.click(page.getByRole("menuitem", { name: "Details" }));
  }
  await waitFor(() => {
    expect(el.querySelector(".layout.details")).not.toBeNull();
  });
}

/** Where focus is, as F6 names the regions. */
function region(): string {
  const at = document.activeElement;
  if (at?.closest("aside[aria-label=Details]")) return "details";
  if (at?.closest("nav[aria-label=Breadcrumb]")) return "path";
  if (at?.closest("nav[aria-label=Places]")) return "places";
  return at?.closest(".content") ? "list" : "outside";
}

describe("F6 where the sidebar is hidden", () => {
  it.each([
    [600, true, ["details", "path", "list", "details"]],
    [390, false, ["path", "list", "path"]],
  ])(
    "goes_round_the_regions_on_screen_at_%i_px",
    async (width, details, visited) => {
      const el = await open(width);
      if (details) await openDetails(el);
      expect(el.querySelector(".sidebar")?.checkVisibility() ?? false).toBe(
        false,
      );
      el.querySelector<HTMLElement>("[role=listbox]")?.focus();
      expect(region()).toBe("list");

      for (const [press, next] of visited.entries()) {
        await userEvent.keyboard("{F6}");
        expect(region(), `after press ${String(press + 1)}`).toBe(next);
      }
    },
  );
});

describe("The toolbar between a phone and a desktop", () => {
  it("still_names_new_folder_and_upload_in_the_default_window", async () => {
    const el = await open(880);
    await fits(el);
    expect(button(el, "New folder")).toBeDefined();
    expect(button(el, "Upload")).toBeDefined();
  });

  it.each([600, 760, 880, 900, 1100, 1280, 1600])(
    "fits_%i_px_with_details_closed_and_open",
    async (width) => {
      const el = await open(width);
      await fits(el);
      await openDetails(el);
      await fits(el);
      opensWith(el);
      // Where Details push the sidebar out, its places are in More.
      if (!el.querySelector(".sidebar")?.checkVisibility())
        expect(
          el.querySelector('[role=menu][aria-label="More"]')?.textContent,
        ).toContain("Trash");
    },
  );
});

// A browser set to a larger font widens every `rem`; the texts follow where `--text-scale` is set.
describe("A larger font in the browser", () => {
  /** The name of a file has room for twelve letters, and nothing lies over the list. */
  function namesShow(el: HTMLElement): void {
    const name = el.querySelector<HTMLElement>("[data-node] .name");
    const details = el.querySelector("aside[aria-label=Details]");
    if (!name) throw new Error("no name");
    const probe = document.createElement("span");
    probe.textContent = "Invoice 2026";
    probe.style.whiteSpace = "nowrap";
    name.append(probe);
    const wanted = probe.getBoundingClientRect().width;
    probe.remove();
    const right = name.closest(".title")?.getBoundingClientRect().right ?? 0;
    expect(
      right - name.getBoundingClientRect().left,
      "the name",
    ).toBeGreaterThanOrEqual(wanted);
    expect(right).toBeLessThanOrEqual(
      details?.getBoundingClientRect().left ?? window.innerWidth,
    );
  }

  const sizes = [320, 768, 1056, 1280].flatMap((width) =>
    [16, 24, 32].flatMap((font) =>
      [1, font / 16].map((scale) => [width, font, scale] as const),
    ),
  );
  it.each([...new Map(sizes.map((size) => [size.join(), size])).values()])(
    "names_and_path_show_at_%i_px_with_a_font_of_%i_px_and_text_%f",
    async (width, font, scale) => {
      const root = document.documentElement.style;
      root.fontSize = `${String(font)}px`;
      root.setProperty("--text-scale", String(scale));
      const el = await open(width);
      await fits(el);
      namesShow(el);
      await openDetails(el);
      // One pane: the details are a page of their own.
      if (!el.querySelector(".main")?.checkVisibility()) return;
      await fits(el);
      namesShow(el);
    },
  );
});

describe("A long word in the path", () => {
  // The fallback font differs between computers; wide letters stand in for a wide one.
  it.each([0, 0.1, 0.25])(
    "breaks_instead_of_widening_the_window_with_letters_%f_em_apart",
    async (apart) => {
      const root = document.documentElement.style;
      root.fontSize = "32px";
      root.setProperty("--text-scale", "2");
      const sheet = document.createElement("style");
      sheet.textContent = `.trail * { letter-spacing: ${String(apart)}em }`;
      document.head.append(sheet);
      cleanup.push(() => {
        sheet.remove();
      });
      const el = await open(320);
      await fits(el);
      const names = [...el.querySelectorAll(".trail li > :last-child")];
      expect(names.length).toBeGreaterThan(1);
      for (const name of names)
        expect(
          name.getBoundingClientRect().right,
          name.textContent,
        ).toBeLessThanOrEqual(
          el.querySelector(".trail")?.getBoundingClientRect().right ?? 0,
        );
    },
  );
});

describe("Details as a page of their own", () => {
  const MANY = Array.from({ length: 60 }, (_, i) =>
    node(fileId(100 + i), `page ${String(i).padStart(2, "0")}.pdf`, {
      media_type: "application/pdf",
    }),
  );

  it.each([
    [768, 32, "toolbar"],
    [768, 32, "row"],
    [390, 16, "toolbar"],
    [390, 16, "row"],
  ])(
    "closing_returns_to_the_same_place_and_focus_at_%i_px_with_a_font_of_%i_px_from_the_%s",
    async (width, font, from) => {
      document.documentElement.style.fontSize = `${String(font)}px`;
      const el = await open(width, 700, MANY);
      const list = el.querySelector<HTMLElement>("[role=listbox]");
      if (!list) throw new Error("no list");
      list.scrollTop = 1200;
      const row = await waitFor(() => {
        const found = [
          ...list.querySelectorAll<HTMLElement>("[data-node]"),
        ].find((each) => {
          const box = each.getBoundingClientRect();
          return box.top > 300 && box.bottom < 600;
        });
        if (!found) throw new Error("no row in view");
        return found;
      });
      await userEvent.click(row);
      const place = list.scrollTop;
      const top = row.getBoundingClientRect().top;
      const active = list.getAttribute("aria-activedescendant");

      if (from === "toolbar") await openDetails(el);
      else {
        await userEvent.click(row, { button: "right" });
        await userEvent.click(page.getByRole("menuitem", { name: "Details" }));
      }
      await waitFor(() => {
        expect(el.querySelector(".main")?.checkVisibility()).toBe(false);
      });
      expect(region(), "opened").toBe("details");
      await userEvent.click(
        page.getByRole("button", { name: "Close details" }),
      );

      await waitFor(() => {
        expect(list.checkVisibility()).toBe(true);
        expect(list.scrollTop).toBe(place);
        expect(row.isConnected && row.getBoundingClientRect().top).toBe(top);
      });
      expect(list.getAttribute("aria-activedescendant")).toBe(active);
      expect(document.activeElement).toBe(
        from === "row" ? list : button(el, "More"),
      );
    },
  );
});

describe("A new note from the keyboard", () => {
  it.each([880, 390])("starts_and_returns_focus_at_%i_px", async (width) => {
    const el = await open(width);
    const opener = button(el, width < 560 ? "Add" : "New note") as HTMLElement;
    opener.focus();
    await userEvent.keyboard("{Enter}");
    if (width < 560)
      await userEvent.click(page.getByRole("menuitem", { name: "New note" }));
    await waitFor(() => {
      expect(document.activeElement?.tagName).toBe("INPUT");
    });
    await userEvent.keyboard("Shopping{Enter}");
    await waitFor(() => {
      expect(document.activeElement?.getAttribute("aria-label")).toMatch(
        /^Text of/,
      );
    });
    await userEvent.keyboard("Milk, eggs");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(document.activeElement).toBe(opener);
    });
  });

  // Safari's page zoom also raises `scale`, but shows the whole width.
  it.each([
    ["100 %", 1, 750, 338, 46],
    ["150 %", 1.5, 500, 225, 31],
  ])(
    "shows_the_line_when_the_keyboard_is_open_already %s",
    async (_, scale, width, height, left) => {
      const seen = Object.assign(new EventTarget(), {
        width,
        height,
        offsetTop: 0,
        scale,
      });
      const real = window.visualViewport;
      const matches = window.matchMedia.bind(window);
      Object.defineProperty(window, "visualViewport", {
        value: seen,
        configurable: true,
      });
      window.matchMedia = (query) =>
        query === "(pointer: coarse)"
          ? Object.assign(new EventTarget(), matches("all"), { matches: true })
          : matches(query);
      try {
        const el = await open(width, height);
        await userEvent.click(button(el, "Add") as HTMLElement);
        await userEvent.click(page.getByRole("menuitem", { name: "New note" }));
        await waitFor(() => {
          expect(document.activeElement?.tagName).toBe("INPUT");
        });
        const keyboard = (room: number): void => {
          seen.height = room;
          seen.dispatchEvent(new Event("resize"));
        };
        // The keyboard comes for the name and stays for the text.
        keyboard(left);
        await userEvent.keyboard("Shopping{Enter}");
        await waitFor(() => {
          expect(document.activeElement?.getAttribute("aria-label")).toMatch(
            /^Text of/,
          );
        });
        const inView = async (): Promise<void> => {
          // The text scrolls once more after it was laid out.
          for (let n = 0; n < 5; n++) await new Promise(requestAnimationFrame);
          const line = document.activeElement?.querySelector(".cm-line");
          const { top, bottom } = line?.getBoundingClientRect() ?? {};
          expect(top).toBeGreaterThanOrEqual(0);
          expect(bottom).toBeLessThanOrEqual(left);
        };
        await inView();
        for (const letter of "Milk") {
          await userEvent.keyboard(letter);
          await inView();
        }
        keyboard(height);
        keyboard(left);
        await inView();
      } finally {
        Object.defineProperty(window, "visualViewport", {
          value: real,
          configurable: true,
        });
        window.matchMedia = matches;
      }
    },
  );
});

// An iPhone whose pages are shown at 150 %, for somebody who needs larger text.
describe("A new note in large text", () => {
  it.each([
    ["upright", 268, 476],
    ["sideways", 500, 225],
  ])("nothing_covers_the_buttons_or_the_text %s", async (_, width, height) => {
    const el = await open(width, height);
    await userEvent.click(button(el, "Add") as HTMLElement);
    await userEvent.click(page.getByRole("menuitem", { name: "New note" }));
    await waitFor(() => {
      expect(document.activeElement?.tagName).toBe("INPUT");
    });
    await userEvent.keyboard("Shopping{Enter}");
    await waitFor(() => {
      expect(document.activeElement?.getAttribute("aria-label")).toMatch(
        /^Text of/,
      );
    });
    const dialog = document.activeElement?.closest("dialog");
    if (!dialog) throw new Error("no editor");
    await Promise.all(dialog.getAnimations().map((a) => a.finished));
    await userEvent.keyboard("Milk");
    const at = (part: Element | null): Element[] => {
      if (!part) return [];
      const { left, top, width, height } = part.getBoundingClientRect();
      return document.elementsFromPoint(left + width / 2, top + height / 2);
    };
    expect(
      at(dialog.querySelector(".cm-line"))[0]?.closest(".cm-editor"),
    ).toBeTruthy();
    const said = [...dialog.querySelectorAll("p, label")];
    const buttons = [...dialog.querySelectorAll("button")];
    expect(said.length).toBeGreaterThan(1);
    for (const one of buttons) {
      one.scrollIntoView({ block: "nearest" });
      expect(at(one)[0]?.closest("button")).toBe(one);
      expect(at(one).filter((under) => said.includes(under))).toEqual([]);
    }
    for (const one of said) {
      one.scrollIntoView({ block: "nearest" });
      expect(one.contains(at(one)[0] ?? null)).toBe(true);
    }
  });

  // The shell's own bars leave Files less than the page.
  it.each([
    ["upright", 268, 476],
    ["sideways", 500, 150],
  ])("the_menu_stays_in_the_window %s", async (_, width, height) => {
    const el = await open(width, height);
    await userEvent.click(button(el, "Add") as HTMLElement);
    const menu = el.querySelector(":popover-open")?.getBoundingClientRect();
    expect(menu?.left).toBeGreaterThanOrEqual(0);
    expect(menu?.top).toBeGreaterThanOrEqual(0);
    expect(menu?.right).toBeLessThanOrEqual(width);
    expect(menu?.bottom).toBeLessThanOrEqual(height);
    await userEvent.click(page.getByRole("menuitem", { name: "New note" }));
  });

  it("the_count_covers_no_row_in_a_low_window", async () => {
    const el = await open(500, 110);
    const count = el.querySelector("[data-summary]")?.getBoundingClientRect();
    const row = el
      .querySelector(`[data-node="${NOTE.id}"]`)
      ?.getBoundingClientRect();
    expect(count?.top).toBeGreaterThanOrEqual(row?.bottom ?? Infinity);
  });

  it.each([
    ["upright", 268, 476],
    ["sideways", 500, 225],
  ])(
    "the_question_before_a_draft_goes_is_seen %s",
    async (_, width, height) => {
      const el = await open(width, height);
      await userEvent.click(button(el, "Add") as HTMLElement);
      await userEvent.click(page.getByRole("menuitem", { name: "New note" }));
      await waitFor(() => {
        expect(document.activeElement?.tagName).toBe("INPUT");
      });
      await userEvent.keyboard("Shopping{Enter}");
      await userEvent.click(
        page.getByRole("button", { name: "Discard draft" }),
      );
      const keep = page.getByRole("button", { name: "Keep editing" }).element();
      const go = page
        .getByRole("button", { name: "Discard", exact: true })
        .element();
      expect(document.activeElement).toBe(keep);
      for (const one of [keep, go]) {
        const { left, top, width, height } = one.getBoundingClientRect();
        expect(
          one.contains(
            document.elementFromPoint(left + width / 2, top + height / 2),
          ),
        ).toBe(true);
      }
    },
  );
});
