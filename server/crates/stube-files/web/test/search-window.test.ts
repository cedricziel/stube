import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  page,
  pathPath,
  problem,
  searchHit,
  searchKey,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Docs");
const TAX = node(fileId(9), "tax.pdf", { media_type: "application/pdf" });
const NOTE = node(fileId(10), "Entwurf.txt", { media_type: "text/plain" });
const TAX_HIT = searchHit(TAX.id, "tax.pdf");
const NOTE_HIT = searchHit(
  NOTE.id,
  "Entwurf.txt",
  "…die <b>Kaution</b> beträgt <img src=x onerror=alert(1)> zwei Monate…",
);

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** The window on `route`, with the home folder, Docs and what `api` adds. */
function open(route: string, api: Record<string, unknown> = {}) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route,
    api: {
      ...SPACES,
      ...folder(ROOT, [DOCS]),
      ...folder(DOCS, [TAX, NOTE], [ROOT]),
      [pathPath(TAX.id)]: { items: [ROOT, DOCS] },
      [pathPath(NOTE.id)]: { items: [ROOT, DOCS] },
      ...api,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const field = (el: HTMLElement): Promise<HTMLInputElement> =>
  waitFor(() => {
    const input = el.querySelector<HTMLInputElement>("input[type=search]");
    if (!input) throw new Error("no search field");
    return input;
  });
const type = (input: HTMLInputElement, value: string): void => {
  fireEvent.input(input, { target: { value } });
};
/** The one element `selector` finds. */
const one = (root: ParentNode, selector: string): HTMLElement => {
  const found = root.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
};
const names = (el: HTMLElement): string[] =>
  [...el.querySelectorAll(".result .name")].map((n) => n.textContent);
const button = (el: HTMLElement, label: string): HTMLElement => {
  const found = el.querySelector<HTMLElement>(`[aria-label="${label}"]`);
  if (!found) throw new Error(`no ${label}`);
  return found;
};

describe("Files search window", () => {
  it("the_toolbar_opens_the_search_with_the_cursor_in_the_field", async () => {
    const { el, ctx } = open(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(el.querySelector("[role=listbox]")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    const input = await field(el);
    await waitFor(() => {
      expect(document.activeElement).toBe(input);
    });
    expect(ctx.calls.navigate.at(-1)).toEqual({
      path: "/search",
      replace: false,
    });
    // The folder underneath is not in the way.
    expect(el.querySelector(".bar")?.hasAttribute("hidden")).toBe(true);
  });

  it("slash_opens_the_search_but_a_text_field_keeps_its_slash", async () => {
    const { el } = open(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(el.querySelector("[role=listbox]")).not.toBeNull();
    });
    fireEvent.keyDown(one(el, "[role=listbox]"), {
      key: "/",
    });
    const input = await field(el);
    await waitFor(() => {
      expect(document.activeElement).toBe(input);
    });
    // Typing a slash in the field is not the shortcut: no default is prevented.
    const event = new KeyboardEvent("keydown", {
      key: "/",
      bubbles: true,
      cancelable: true,
    });
    input.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
  });

  it("typing_lists_the_hits_with_their_place_and_keeps_the_query_in_the_route", async () => {
    const { el, ctx } = open("/search", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    type(await field(el), "tax");
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf"]);
    });
    await waitFor(() => {
      expect(el.querySelector(".result .detail")?.textContent).toBe(
        "Home / Docs",
      );
    });
    expect(ctx.calls.navigate.at(-1)).toEqual({
      path: "/search?q=tax",
      replace: true,
    });
  });

  it("a_hit_found_by_its_text_shows_the_text_as_text", async () => {
    const { el } = open("/search", {
      [searchKey({ q: "Kaution" })]: page([NOTE_HIT]),
    });
    type(await field(el), "Kaution");
    const found = await waitFor(() => {
      const line = el.querySelector(".result .found");
      if (!line) throw new Error("no text");
      return line;
    });
    expect(found.textContent).toBe(
      "…die Kaution beträgt <img src=x onerror=alert(1)> zwei Monate…",
    );
    expect(found.querySelector("img")).toBeNull();
  });

  it("the_search_is_all_files_until_it_is_limited_to_the_folder", async () => {
    const { el, ctx } = open(`/folder/${DOCS.id}`, {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
      [searchKey({ q: "tax", folder: DOCS.id })]: page([]),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=listbox]")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf"]);
    });
    const limit = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[role=switch]");
      if (!found) throw new Error("no switch");
      return found;
    });
    expect(el.textContent).toContain("Only in Docs");
    expect(limit.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(limit);
    await waitFor(() => {
      expect(ctx.calls.api).toContain(
        searchKey({ q: "tax", folder: DOCS.id })
          .slice("GET ".length)
          .replace(/^/, "GET "),
      );
    });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(
      `/search?q=tax&in=${encodeURIComponent(DOCS.id)}`,
    );
    await waitFor(() => {
      expect(el.textContent).toContain("No files match");
    });
    expect(el.textContent).toContain("Switch off the limit");
  });

  it("a_search_that_did_not_start_in_a_folder_has_no_limit_to_offer", async () => {
    const { el } = open("/search?q=tax", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    await field(el);
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf"]);
    });
    expect(el.querySelector("[role=switch]")).toBeNull();
  });

  it("a_click_opens_a_file_and_the_folder_button_shows_it_selected_in_its_folder", async () => {
    const { el, ctx } = open("/search?q=tax", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    await waitFor(() => {
      expect(el.querySelector(".result .detail")).not.toBeNull();
    });
    fireEvent.click(one(el, "[data-open]"));
    expect(ctx.calls.objects).toEqual([TAX.id]);

    fireEvent.click(button(el, "Show tax.pdf in its folder"));
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(
        el
          .querySelector("[aria-selected=true] [data-node]")
          ?.getAttribute("data-node"),
      ).toBe(TAX.id);
    });
  });

  it("shift_enter_shows_the_hit_in_its_folder_and_the_arrows_walk_the_hits", async () => {
    const { el, ctx } = open("/search?q=a", {
      [searchKey({ q: "a" })]: page([]),
      [searchKey({ q: "ab" })]: page([TAX_HIT, NOTE_HIT]),
    });
    type(await field(el), "ab");
    await waitFor(() => {
      expect(names(el)).toHaveLength(2);
    });
    await waitFor(() => {
      expect(el.querySelectorAll(".result .detail")).toHaveLength(3);
    });
    const [first, second] = [
      ...el.querySelectorAll<HTMLElement>("[data-open]"),
    ] as [HTMLElement, HTMLElement];
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowDown" });
    expect(document.activeElement).toBe(second);
    fireEvent.keyDown(second, { key: "ArrowUp" });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: "Enter", shiftKey: true });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DOCS.id}`);
  });

  it("a_folder_hit_goes_into_the_folder", async () => {
    const { el, ctx } = open("/search?q=docs", {
      [searchKey({ q: "docs" })]: page([searchHit(DOCS.id, "Docs")]),
      [pathPath(DOCS.id)]: { items: [ROOT] },
    });
    await waitFor(() => {
      expect(el.querySelector("[data-open]")).not.toBeNull();
    });
    fireEvent.click(one(el, "[data-open]"));
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DOCS.id}`);
  });

  it("escape_clears_the_field_and_returns_to_the_folder", async () => {
    const { el, ctx } = open(`/folder/${DOCS.id}`, {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=listbox]")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    const input = await field(el);
    type(input, "tax");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(el.querySelector("input[type=search]")).toBeNull();
    });
    expect(el.querySelector(".bar")?.hasAttribute("hidden")).toBe(false);
    // The search opens empty the next time.
    fireEvent.click(button(el, "Search files"));
    expect((await field(el)).value).toBe("");
  });

  it("back_to_the_route_of_a_search_brings_the_search_back", async () => {
    const { el, ctx } = open("/search?q=tax", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
      [searchKey({ q: "note" })]: page([NOTE_HIT]),
    });
    expect((await field(el)).value).toBe("tax");
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf"]);
    });
    // Opening a file leaves this window as it is.
    fireEvent.click(one(el, "[data-open]"));
    expect(ctx.calls.objects).toHaveLength(1);
    expect((await field(el)).value).toBe("tax");
    // Going elsewhere and back with the browser's history sets the field from the route.
    ctx.navigate(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(el.querySelector("input[type=search]")).toBeNull();
    });
    ctx.navigate("/search?q=note");
    expect((await field(el)).value).toBe("note");
    await waitFor(() => {
      expect(names(el)).toEqual(["Entwurf.txt"]);
    });
  });

  it("typing_fast_is_not_overwritten_by_the_route_echo", async () => {
    const { el } = open("/search", {
      [searchKey({ q: "abc" })]: page([]),
    });
    const input = await field(el);
    type(input, "ab");
    type(input, "abc");
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(input.value).toBe("abc");
  });

  it("says_what_to_do_with_no_text_one_character_no_hit_and_a_failure", async () => {
    const { el } = open("/search", {
      [searchKey({ q: "xy" })]: page([]),
      [searchKey({ q: "xyz" })]: page([]),
      [searchKey({ q: "bad" })]: problem(
        503,
        "urn:stube:problem:unavailable",
        "Search is busy",
      ),
    });
    const input = await field(el);
    expect(el.textContent).toContain("Search your files");
    type(input, "x");
    await waitFor(() => {
      expect(el.textContent).toContain("Type at least 2 characters.");
    });
    type(input, "xy");
    await waitFor(() => {
      expect(el.textContent).toContain(
        "Try a whole word or at least three letters.",
      );
    });
    type(input, "xyz");
    await waitFor(() => {
      expect(el.textContent).toContain(
        "Check the spelling, or try fewer words.",
      );
    });
    type(input, "bad");
    await waitFor(() => {
      expect(el.textContent).toContain("Search is busy");
    });
  });

  it("show_more_loads_the_next_page", async () => {
    const { el } = open("/search?q=txt", {
      [searchKey({ q: "txt" })]: page([TAX_HIT], "c2"),
      [searchKey({ q: "txt", cursor: "c2" })]: page([NOTE_HIT]),
    });
    const more = await waitFor(() => {
      const found = [...el.querySelectorAll("button")].find(
        (b) => b.textContent.trim() === "Show more",
      );
      if (!found) throw new Error("no more");
      return found;
    });
    fireEvent.click(more);
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf", "Entwurf.txt"]);
    });
  });

  it("a_hit_whose_place_is_unknown_stays_and_cannot_show_its_folder_yet", async () => {
    const { el } = open("/search?q=tax", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
      [pathPath(TAX.id)]: problem(404, "urn:stube:problem:not-found"),
    });
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf"]);
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(el.querySelector(".result .detail")).toBeNull();
    expect(
      button(el, "Show tax.pdf in its folder").hasAttribute("disabled"),
    ).toBe(true);
  });

  it("a_file_moved_to_the_trash_in_this_window_is_placed_again_by_the_next_search", async () => {
    let asked = 0;
    const { el } = open(`/folder/${DOCS.id}`, {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
      [pathPath(TAX.id)]: () => {
        asked += 1;
        return Response.json({ items: asked === 1 ? [ROOT, DOCS] : [ROOT] });
      },
      [`DELETE /api/files/v1/nodes/${pathId(NOTE.id)}`]: () =>
        new Response(null, { status: 204 }),
      [`DELETE /api/files/v1/nodes/${pathId(TAX.id)}`]: () =>
        new Response(null, { status: 204 }),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=listbox]")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    await waitFor(() => {
      expect(el.querySelector(".result .detail")?.textContent).toBe(
        "Home / Docs",
      );
    });
    // Back in the folder, a file is trashed; the places found so far are stale.
    fireEvent.keyDown(await field(el), { key: "Escape" });
    await waitFor(() => {
      expect(el.querySelector("input[type=search]")).toBeNull();
    });
    const again = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[role=listbox]");
      if (!found?.querySelector(`[data-node="${NOTE.id}"]`))
        throw new Error("no list");
      return found;
    });
    again.focus();
    fireEvent.keyDown(again, { key: "a", ctrlKey: true });
    fireEvent.keyDown(again, { key: "Delete" });
    await waitFor(() => {
      expect(el.querySelector(`[data-node="${NOTE.id}"]`)).toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    await waitFor(() => {
      expect(el.querySelector(".result .detail")?.textContent).toBe("Home");
    });
    // Asked again after the trash (and once more if a live reload followed).
    expect(asked).toBeGreaterThanOrEqual(2);
  });

  it("the_search_has_no_accessibility_violations", async () => {
    const { el } = open("/search?q=Kaution", {
      [searchKey({ q: "Kaution" })]: page([NOTE_HIT, TAX_HIT]),
    });
    await waitFor(() => {
      expect(names(el)).toHaveLength(2);
    });
    await waitFor(() => {
      expect(el.querySelectorAll(".result .detail")).toHaveLength(3);
    });
    expect(await axeViolations(el)).toEqual([]);
  });
});

const MARKER = "application/x-stube-files-clip";

/** A clipboard as the browser hands one to a copy, cut or paste event. */
function clipboard(data: Record<string, string> = {}, files: File[] = []) {
  const held = new Map(Object.entries(data));
  return {
    files,
    items: [],
    get types() {
      return [...held.keys()];
    },
    setData: (type: string, value: string) => {
      held.set(type, value);
    },
    getData: (type: string) => held.get(type) ?? "",
    held,
  };
}

/** What the window sent besides reads. */
const writes = (ctx: ReturnType<typeof open>["ctx"]): string[] =>
  // A permission check is a POST that changes nothing.
  ctx.calls.api.filter(
    (key) => !key.startsWith("GET ") && !key.endsWith("/authz/check"),
  );

/** The window on Docs with `tax.pdf` selected and the search open on "tax", its hit shown. */
async function searchingFromDocs() {
  const win = open(`/folder/${DOCS.id}`, {
    [searchKey({ q: "tax" })]: page([
      TAX_HIT,
      searchHit(NOTE.id, "Entwurf.txt"),
    ]),
    [searchKey({ q: "tax", folder: DOCS.id })]: page([TAX_HIT]),
  });
  const list = await waitFor(() => {
    const found = win.el.querySelector<HTMLElement>("[role=listbox]");
    if (!found?.querySelector(`[data-node="${TAX.id}"]`))
      throw new Error("no list");
    return found;
  });
  const row = one(list, `[data-node="${TAX.id}"]`).closest<HTMLElement>(
    "[role=option]",
  );
  if (!row) throw new Error("no row");
  fireEvent.click(row, { ctrlKey: true });
  return win;
}

const firstHit = (el: HTMLElement): Promise<HTMLElement> =>
  waitFor(() => one(el, "[data-open]"));

describe("Files search window: the folder under the search stays out of it", () => {
  it.each(["cut", "copy"] as const)(
    "%s_with_a_hit_focused_keeps_nothing_of_the_hidden_selection",
    async (kind) => {
      const { el, ctx } = await searchingFromDocs();
      fireEvent.click(button(el, "Search files"));
      type(await field(el), "tax");
      const hit = await firstHit(el);
      const data = clipboard();
      const proceeded =
        kind === "cut"
          ? fireEvent.cut(hit, { clipboardData: data })
          : fireEvent.copy(hit, { clipboardData: data });
      expect(proceeded).toBe(true);
      expect(data.held.get(MARKER)).toBeUndefined();
      expect(ctx.calls.toast).toEqual([]);
    },
  );

  it("paste_while_searching_moves_nothing_and_uploads_nothing", async () => {
    const { el, ctx } = await searchingFromDocs();
    // Something of Stube's own on the clipboard, and then a file from outside.
    const own = clipboard();
    const list = one(el, "[role=listbox]");
    fireEvent.copy(list, { clipboardData: own });
    expect(own.held.get(MARKER)).toBeTruthy();
    ctx.calls.toast.length = 0;
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    const hit = await firstHit(el);
    expect(fireEvent.paste(hit, { clipboardData: own })).toBe(true);
    const outside = clipboard({}, [new File(["x"], "scan.pdf")]);
    expect(fireEvent.paste(hit, { clipboardData: outside })).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(writes(ctx)).toEqual([]);
    expect(ctx.calls.toast).toEqual([]);
  });

  it("text_in_the_field_is_still_copied_and_pasted_normally", async () => {
    const { el, ctx } = await searchingFromDocs();
    fireEvent.click(button(el, "Search files"));
    const input = await field(el);
    const data = clipboard({ "text/plain": "tax" });
    expect(fireEvent.paste(input, { clipboardData: data })).toBe(true);
    expect(fireEvent.copy(input, { clipboardData: data })).toBe(true);
    expect(data.held.get(MARKER)).toBeUndefined();
    expect(writes(ctx)).toEqual([]);
  });

  it("ctrl_shift_n_opens_no_new_folder_dialog_while_searching", async () => {
    const { el } = await searchingFromDocs();
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    const hit = await firstHit(el);
    const event = new KeyboardEvent("keydown", {
      key: "N",
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    hit.dispatchEvent(event);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.querySelector("[role=dialog], dialog[open]")).toBeNull();
  });

  it("a_file_dropped_while_searching_is_refused_with_a_message", async () => {
    const { el, ctx } = await searchingFromDocs();
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    await firstHit(el);
    const target = one(el, ".search-results");
    const dataTransfer = {
      items: [],
      files: [new File(["x"], "scan.pdf")],
      types: ["Files"],
    };
    // The browser must not open the file in place of the app.
    expect(fireEvent.dragOver(target, { dataTransfer })).toBe(false);
    expect(fireEvent.drop(target, { dataTransfer })).toBe(false);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(writes(ctx)).toEqual([]);
    expect(ctx.calls.toast).toContainEqual({
      message: "Close the search to add files to a folder.",
      opts: { kind: "error" },
    });
  });

  it("the_details_of_a_hidden_item_close_when_the_search_opens", async () => {
    const { el } = await searchingFromDocs();
    fireEvent.click(button(el, "Details"));
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details]")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    await field(el);
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details]")).toBeNull();
    });
  });
});

describe("Files search window: keyboard and focus", () => {
  it("switching_the_limit_keeps_the_focus_on_the_switch", async () => {
    const { el } = open(`/folder/${DOCS.id}`, {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
      [searchKey({ q: "tax", folder: DOCS.id })]: page([]),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=listbox]")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    type(await field(el), "tax");
    const toggle = one(el, "[role=switch]");
    toggle.focus();
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(toggle.getAttribute("aria-checked")).toBe("true");
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.activeElement).toBe(toggle);
  });

  it("coming_back_to_the_search_puts_the_cursor_in_the_field_again", async () => {
    const { el, ctx } = open("/search?q=tax", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    const input = await field(el);
    await waitFor(() => {
      expect(document.activeElement).toBe(input);
    });
    ctx.navigate(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(el.querySelector("input[type=search]")).toBeNull();
    });
    ctx.navigate("/search?q=tax");
    const again = await field(el);
    await waitFor(() => {
      expect(document.activeElement).toBe(again);
    });
  });

  it("arrow_down_goes_to_the_first_hit_and_arrow_up_on_it_back_to_the_field", async () => {
    const { el } = open("/search", {
      [searchKey({ q: "tax" })]: page([TAX_HIT, NOTE_HIT]),
    });
    const input = await field(el);
    type(input, "tax");
    const first = await firstHit(el);
    fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: "ArrowUp" });
    expect(document.activeElement).toBe(input);
  });

  it("enter_in_the_field_opens_the_first_hit_of_the_text_in_the_field", async () => {
    const { el, ctx } = open("/search", {
      [searchKey({ q: "tax" })]: page([TAX_HIT, NOTE_HIT]),
    });
    const input = await field(el);
    type(input, "tax");
    await firstHit(el);
    await waitFor(() => {
      expect(names(el)).toEqual(["tax.pdf", "Entwurf.txt"]);
    });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(ctx.calls.objects).toEqual([TAX.id]);
  });

  it("enter_does_nothing_while_the_answer_is_not_there_yet_or_is_for_other_text", async () => {
    const { el, ctx } = open("/search", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
      [searchKey({ q: "taxes" })]: page([]),
    });
    const input = await field(el);
    type(input, "tax");
    // Still waiting for the first answer.
    fireEvent.keyDown(input, { key: "Enter" });
    await firstHit(el);
    // The hits belong to "tax", the field now says "taxes".
    type(input, "taxes");
    fireEvent.keyDown(input, { key: "Enter" });
    expect(ctx.calls.objects).toEqual([]);
  });

  it("enter_while_composing_text_is_not_an_open", async () => {
    const { el, ctx } = open("/search", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    const input = await field(el);
    type(input, "tax");
    await firstHit(el);
    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    expect(ctx.calls.objects).toEqual([]);
  });

  it("closing_a_search_opened_from_shared_with_me_returns_there", async () => {
    const { el, ctx } = open("/shared", {
      "GET /api/files/v1/shared": page([]),
    });
    await waitFor(() => {
      expect(button(el, "Search files")).not.toBeNull();
    });
    fireEvent.click(button(el, "Search files"));
    fireEvent.click(button(await waitFor(() => el), "Close search"));
    expect(ctx.calls.navigate.at(-1)?.path).toBe("/shared");
  });

  it("f6_reaches_the_search_header_and_the_results_while_searching", async () => {
    const { el } = open("/search", {
      [searchKey({ q: "tax" })]: page([TAX_HIT]),
    });
    const input = await field(el);
    type(input, "tax");
    const first = await firstHit(el);
    const root = one(el, ".files");
    // Places, the field, the results, round to Places.
    input.focus();
    fireEvent.keyDown(input, { key: "F6" });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: "F6" });
    expect(
      document.activeElement?.closest("nav[aria-label=Places]"),
    ).not.toBeNull();
    fireEvent.keyDown(document.activeElement ?? root, { key: "F6" });
    expect(document.activeElement).toBe(input);
    fireEvent.keyDown(input, { key: "F6", shiftKey: true });
    expect(
      document.activeElement?.closest("nav[aria-label=Places]"),
    ).not.toBeNull();
  });

  it("a_route_back_to_a_text_typed_earlier_is_not_swallowed_by_a_coalesced_echo", async () => {
    const { el, ctx } = open("/search", {
      [searchKey({ q: "ab" })]: page([]),
      [searchKey({ q: "abc" })]: page([]),
    });
    const input = await field(el);
    // The host answers navigations late and tells the window only the last route.
    const real = ctx.navigate.bind(ctx);
    const held: [string, { replace?: boolean } | undefined][] = [];
    ctx.navigate = (path, opts) => {
      held.push([path, opts]);
    };
    type(input, "ab");
    type(input, "abc");
    ctx.navigate = real;
    const last = held.at(-1);
    if (!last) throw new Error("nothing navigated");
    real(...last);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(input.value).toBe("abc");
    ctx.navigate("/search?q=ab");
    await waitFor(() => {
      expect(input.value).toBe("ab");
    });
  });
});
