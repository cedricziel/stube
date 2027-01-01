import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const PHOTOS = node(folderId(3), "Photos", {
  modified_at: "2026-07-14T10:00:00Z",
});
const SCAN = node(fileId(9), "scan.pdf", {
  size: 4_800_000,
  media_type: "application/pdf",
  modified_at: "2026-07-14T10:00:00Z",
});

const OLD = node(fileId(10), "lease.pdf", {
  size: 1000,
  media_type: "application/pdf",
  modified_at: "2025-07-14T10:00:00Z",
});

const cleanup: (() => unknown)[] = [];
// The rows leave out this year's year, so "this year" must not be the day the tests run.
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2026-08-01T12:00:00Z") });
});
afterEach(async () => {
  vi.useRealTimers();
  for (const off of cleanup.splice(0)) await off();
  Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  document.body.replaceChildren();
});

async function open(width = 1200, items = [PHOTOS, SCAN]) {
  Object.defineProperty(HTMLElement.prototype, "clientWidth", {
    configurable: true,
    get: () => width,
  });
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: { ...SPACES, ...folder(ROOT, items) },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  await waitFor(() => {
    if (!el.querySelector(`[data-node="${items.at(-1)?.id ?? ""}"]`))
      throw new Error("no rows");
  });
  return { el, ui: within(el) };
}

const row = (el: HTMLElement, id: string): HTMLElement => {
  const found = el.querySelector<HTMLElement>(`[data-node="${id}"]`);
  if (!found) throw new Error(`no ${id}`);
  return found;
};
const said = (node: Element | null): string =>
  node?.textContent.replace(/\s+/g, " ").trim() ?? "";
const menuItems = (el: HTMLElement, label: string): string[] =>
  [
    ...el.querySelectorAll(
      `[role=menu][aria-label="${label}"] [role=menuitem]`,
    ),
  ].map(said);

describe("The Files frame", () => {
  it("names_what_adds_things_and_says_which_view_is_on", async () => {
    const { el, ui } = await open();

    expect(said(ui.getByRole("button", { name: "New folder" }))).toBe(
      "New folder",
    );
    expect(said(ui.getByRole("button", { name: "Upload" }))).toBe("Upload");
    const list = ui.getByRole("button", { name: "Show as list" });
    const grid = ui.getByRole("button", { name: "Show as grid" });
    expect([
      list.getAttribute("aria-pressed"),
      grid.getAttribute("aria-pressed"),
    ]).toEqual(["true", "false"]);
    fireEvent.click(grid);
    await waitFor(() => {
      expect(grid.getAttribute("aria-pressed")).toBe("true");
    });
    expect(ui.queryByRole("button", { name: "Add" })).toBeNull();
    expect(ui.queryByRole("button", { name: "More" })).toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("shows_name_modified_and_size_and_still_tells_the_kind", async () => {
    const { el, ui } = await open();

    expect(ui.getAllByRole("button", { name: /^Sort by / }).map(said)).toEqual([
      "Name",
      "Modified",
      "Size",
    ]);
    const scan = row(el, SCAN.id);
    expect(said(scan)).toContain("PDF");
    expect(said(scan.querySelector(".size"))).toBe("4.8 MB");
    expect(said(row(el, PHOTOS.id).querySelector(".size"))).toBe("");
    expect(scan.querySelector("[data-tile]")?.getAttribute("data-tile")).toBe(
      "file",
    );
    expect(
      row(el, PHOTOS.id)
        .querySelector("[data-tile]")
        ?.getAttribute("data-tile"),
    ).toBe("folder");
  });

  it("says_how_many_items_are_shown_and_selected", async () => {
    const { el, ui } = await open();
    const footer = (): string => said(el.querySelector("[data-summary]"));
    expect(footer()).toBe("2 items");

    fireEvent.click(row(el, SCAN.id));
    await waitFor(() => {
      expect(footer()).toBe("2 items · 1 selected");
    });
    expect(ui.getByRole("listbox")).toBeTruthy();
  });

  it("offers_one_add_button_and_more_on_a_phone", async () => {
    const { el, ui } = await open(390);

    expect(ui.getByRole("button", { name: "Add" })).toBeTruthy();
    expect(ui.queryByRole("button", { name: "New folder" })).toBeNull();
    expect(ui.queryByRole("button", { name: "Upload" })).toBeNull();
    expect(ui.queryByRole("button", { name: "Search files" })).toBeNull();
    expect(menuItems(el, "Add")).toEqual([
      "New folder",
      "New note",
      "Upload files",
      "Upload folder",
      "Add paperwork",
    ]);
    const more = menuItems(el, "More");
    for (const label of [
      "Search files",
      "Show as grid",
      "Details",
      "File requests",
      "Private bills",
    ])
      expect(more).toContain(label);
    expect(said(row(el, SCAN.id).querySelector(".under"))).toMatch(
      /^Jul 14 · 4\.8 MB$/,
    );
    expect(said(row(el, PHOTOS.id).querySelector(".under"))).toBe("Jul 14");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("sorts_from_more_on_a_phone_and_reverses_the_current_one", async () => {
    const { el, ui } = await open(390);
    const sorting = () =>
      menuItems(el, "More").filter((label) => label.startsWith("Sort by"));
    const pressed = () =>
      said(ui.getByRole("button", { name: /^Sort by /, pressed: true }));
    expect(sorting()).toEqual([
      "Sort by name (A to Z)",
      "Sort by date modified",
      "Sort by size",
    ]);

    fireEvent.click(
      ui.getByRole("menuitem", { name: /^Sort by size/, hidden: true }),
    );
    await waitFor(() => {
      expect(sorting()).toContain("Sort by size (smallest first)");
    });
    expect(pressed()).toBe("Size");
    fireEvent.click(
      ui.getByRole("menuitem", { name: /^Sort by size/, hidden: true }),
    );
    await waitFor(() => {
      expect(sorting()).toContain("Sort by size (largest first)");
    });
    // Words in the name, not a key hint: a screen reader and a touch screen get them too.
    expect(
      el.querySelector(
        '[role=menu][aria-label="More"] [aria-keyshortcuts*="first"]',
      ),
    ).toBeNull();

    fireEvent.click(
      ui.getByRole("menuitem", {
        name: /^Sort by date modified/,
        hidden: true,
      }),
    );
    await waitFor(() => {
      expect(sorting()).toContain("Sort by date modified (oldest first)");
    });
    fireEvent.click(
      ui.getByRole("menuitem", {
        name: /^Sort by date modified/,
        hidden: true,
      }),
    );
    await waitFor(() => {
      expect(sorting()).toContain("Sort by date modified (newest first)");
    });
  });

  it("gives_the_year_of_a_date_from_an_earlier_one", async () => {
    const { el } = await open(390, [OLD]);

    expect(said(row(el, OLD.id).querySelector(".under"))).toMatch(
      /^Jul 14, 2025 · /,
    );
  });
});
