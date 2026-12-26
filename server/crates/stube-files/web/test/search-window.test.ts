import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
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
        searchKey({ q: "tax", folder: DOCS.id }).slice("GET ".length).replace(/^/, "GET "),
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
        el.querySelector("[aria-selected=true] [data-node]")?.getAttribute(
          "data-node",
        ),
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
    const [first, second] = [...el.querySelectorAll<HTMLElement>("[data-open]")] as [HTMLElement, HTMLElement];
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
      expect(el.textContent).toContain("Try a whole word or at least three letters.");
    });
    type(input, "xyz");
    await waitFor(() => {
      expect(el.textContent).toContain("Check the spelling, or try fewer words.");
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
      expect(el.querySelector(".result .detail")?.textContent).toBe("Home / Docs");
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
