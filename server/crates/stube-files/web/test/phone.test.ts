import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";
import { axeViolations } from "./axe.ts";

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Docs");
const MANY = Array.from({ length: 40 }, (_, i) =>
  node(fileId(100 + i), `photo-${String(i).padStart(2, "0")}.jpg`),
);

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** The list once it shows `first`; a folder's list is made anew for each folder. */
const listOf = (el: HTMLElement, first: string): Promise<HTMLElement> =>
  waitFor(() => {
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list?.querySelector(`[data-node="${first}"]`))
      throw new Error(`no ${first}`);
    return list;
  });

describe("Phone layout", () => {
  it("phone_back_returns_to_parent_with_scroll_position", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${HOME}`,
      api: {
        ...SPACES,
        ...folder(ROOT, [DOCS, ...MANY]),
        ...folder(DOCS, [node(fileId(9), "tax.pdf")], [ROOT]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    // The space's root, scrolled down a little.
    const home = await listOf(el, DOCS.id);
    home.scrollTop = 400;
    fireEvent.scroll(home);

    // Into a folder: it starts at the top and offers Back.
    ctx.navigate(`/folder/${DOCS.id}`);
    const docs = await listOf(el, fileId(9));
    expect(docs.scrollTop).toBe(0);
    const back = el.querySelector<HTMLButtonElement>(
      'button[aria-label="Back"]',
    );
    if (!back) throw new Error("no Back");

    // Back shows the parent where it was left.
    fireEvent.click(back);
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${HOME}`);
    const again = await listOf(el, DOCS.id);
    await waitFor(() => {
      expect(again.scrollTop).toBe(400);
    });
    // The space's root has nothing above it, so there is no Back.
    expect(el.querySelector('button[aria-label="Back"]')).toBeNull();
  });

  it("phone_back_closes_details_before_leaving_the_folder", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${DOCS.id}`,
      api: {
        ...SPACES,
        ...folder(ROOT, [DOCS]),
        ...folder(DOCS, [node(fileId(9), "tax.pdf")], [ROOT]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    await listOf(el, fileId(9));
    const toggle = el.querySelector<HTMLButtonElement>(
      'button[aria-label="Details"]',
    );
    if (!toggle) throw new Error("no Details");
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details]")).not.toBeNull();
    });

    // Back closes the details and keeps the folder.
    const back = (): HTMLButtonElement => {
      const el2 = el.querySelector<HTMLButtonElement>(
        'button[aria-label="Back"]',
      );
      if (!el2) throw new Error("no Back");
      return el2;
    };
    fireEvent.click(back());
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details]")).toBeNull();
    });
    expect(ctx.calls.navigate).toHaveLength(0);

    // The next Back leaves for the parent.
    fireEvent.click(back());
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${HOME}`);
  });

  // The app's bar has its own Back, so Files' control to the parent must not look like it.
  it("in_the_app_the_way_to_the_parent_is_up_not_back", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${DOCS.id}`,
      save: vi.fn(),
      api: {
        ...SPACES,
        ...folder(ROOT, [DOCS]),
        ...folder(DOCS, [node(fileId(9), "tax.pdf")], [ROOT]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    await listOf(el, fileId(9));
    const button = (label: string): HTMLButtonElement | null =>
      el.querySelector(`button[aria-label="${label}"]`);
    const press = (label: string): void => {
      const target = button(label);
      if (!target) throw new Error(`no ${label}`);
      fireEvent.click(target);
    };
    expect(button("Back")).toBeNull();

    // Open details are closed by Back; nothing goes up until they are gone.
    press("Details");
    await waitFor(() => {
      expect(button("Back")).not.toBeNull();
    });
    expect(button("Up a folder")).toBeNull();
    press("Back");
    await waitFor(() => {
      expect(button("Up a folder")).not.toBeNull();
    });
    press("Up a folder");
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${HOME}`);
  });

  it("overlapping_presses_cannot_reopen_old_note_actions", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const note = node(fileId(8), "Route.md");
    const ctx = filesContext({
      route: `/folder/${DOCS.id}`,
      api: {
        ...SPACES,
        ...folder(ROOT, [DOCS]),
        ...folder(DOCS, [note], [ROOT]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    const row = (await listOf(el, note.id)).querySelector<HTMLElement>(
      "[data-node]",
    );
    if (!row) throw new Error("no note");
    vi.useFakeTimers();
    try {
      fireEvent.pointerDown(row, { pointerType: "touch", pointerId: 1 });
      fireEvent.pointerDown(row, { pointerType: "touch", pointerId: 2 });
      ctx.navigate(`/folder/${HOME}`);
      await vi.advanceTimersByTimeAsync(0);
      expect(el.querySelector(`[data-node="${DOCS.id}"]`)).not.toBeNull();
      await vi.advanceTimersByTimeAsync(600);
      expect(el.querySelector("dialog[open]")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("long_press_selects_and_opens_action_sheet", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${HOME}`,
      api: {
        ...SPACES,
        ...folder(ROOT, [DOCS, ...MANY]),
        ...folder(DOCS, [node(fileId(9), "tax.pdf")], [ROOT]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    const row = (await listOf(el, DOCS.id)).querySelector<HTMLElement>(
      `[data-node="${DOCS.id}"]`,
    );
    if (!row) throw new Error("no row");

    // A press held down selects the row and offers its actions.
    vi.useFakeTimers();
    fireEvent.pointerDown(row, {
      pointerType: "touch",
      clientX: 10,
      clientY: 10,
    });
    vi.advanceTimersByTime(600);
    vi.useRealTimers();

    const sheet = await waitFor(() => {
      const dialog = el.querySelector<HTMLDialogElement>("dialog[open]");
      if (!dialog) throw new Error("no action sheet");
      return dialog;
    });
    expect(sheet.textContent).toContain("Move to trash");
    expect(row.closest("[role=option]")?.getAttribute("aria-selected")).toBe(
      "true",
    );
    expect(await axeViolations(el)).toEqual([]);

    // Letting go of a held press does not also open the folder.
    fireEvent.pointerUp(row, { pointerType: "touch" });
    fireEvent.click(row);
    expect(ctx.calls.navigate).toHaveLength(0);

    // The sheet's Details action opens the details pane.
    const actions = [...sheet.querySelectorAll("button")];
    const details = actions.find((b) => b.textContent.trim() === "Details");
    if (!details) throw new Error("no Details action");
    fireEvent.click(details);
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details]")).not.toBeNull();
    });
    expect(el.querySelector("dialog[open]")).toBeNull();
  });
});
