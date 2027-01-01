import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import {
  FAMILY,
  SPACES_PATH,
  HOME,
  SETTINGS,
  SPACES,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Documents");
const YEAR = node(folderId(4), "2024");
const HOME_ROOT = node(HOME, "");

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(
  route: string,
  api: Record<string, unknown>,
  spaces: Record<string, unknown> = SPACES,
) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({ route, api: { ...spaces, ...api } });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const names = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("[data-node] .name")].map((e) =>
    e.textContent.trim(),
  );

describe("Files views", () => {
  it("list_renders_10000_rows_virtualised", async () => {
    const many = Array.from({ length: 10_000 }, (_, i) =>
      node(fileId(1000 + i), `photo-${String(i).padStart(5, "0")}.jpg`),
    );
    const { el } = open(`/folder/${DOCS.id}`, folder(DOCS, many, [HOME_ROOT]));
    const first = await waitFor(() => {
      const option = el.querySelector("[role=option]");
      if (!option) throw new Error("no rows yet");
      return option;
    });
    expect(first.getAttribute("aria-setsize")).toBe("10000");
    expect(el.querySelectorAll("[role=option]").length).toBeLessThan(50);
  });

  it("error_state_shows_problem_title", async () => {
    const { el } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: Response.json(
        {
          type: "urn:stube:problem:forbidden",
          title: "You cannot view this folder",
          status: 403,
        },
        {
          status: 403,
          headers: { "content-type": "application/problem+json" },
        },
      ),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=alert]")?.textContent).toContain(
        "You cannot view this folder",
      );
    });
  });

  it("dot_files_hidden_unless_show_hidden", async () => {
    const items = [
      node(fileId(10), ".DS_Store"),
      node(fileId(11), "notes.txt"),
    ];
    const hidden = open(`/folder/${DOCS.id}`, folder(DOCS, items, [HOME_ROOT]));
    await waitFor(() => {
      expect(names(hidden.el)).toEqual(["notes.txt"]);
    });
    const shown = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, items, [HOME_ROOT]),
      [SETTINGS]: {
        household: {},
        account: { default_view: "list", show_hidden: true, sort: "name" },
      },
    });
    await waitFor(() => {
      expect(names(shown.el)).toEqual([".DS_Store", "notes.txt"]);
    });
  });

  it("empty_folder_says_so", async () => {
    const { el } = open(`/folder/${DOCS.id}`, folder(DOCS, [], [HOME_ROOT]));
    await waitFor(() => {
      expect(el.textContent).toContain("This folder is empty");
    });
  });

  it("breadcrumbs_name_the_space_and_ancestors", async () => {
    const { el, ctx } = open(
      `/folder/${YEAR.id}`,
      folder(YEAR, [], [HOME_ROOT, DOCS]),
    );
    const nav = await waitFor(() => {
      const found = el.querySelector("nav[aria-label=Breadcrumb]");
      if (!found?.textContent.includes("2024")) throw new Error("no crumbs");
      return found;
    });
    expect(
      [...nav.querySelectorAll("li")].map((li) => li.textContent.trim()),
    ).toEqual(["Home", "Documents", "2024"]);
    const docs = [...nav.querySelectorAll("a")].find(
      (a) => a.textContent.trim() === "Documents",
    );
    if (!docs) throw new Error("no Documents crumb");
    fireEvent.click(docs);
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DOCS.id}`);
  });

  const THEIRS = node(folderId(8), "Home", { parent: null });
  const space = (shared_space?: object) => ({
    "POST /api/v1/objects/resolve": {
      items: [
        { id: THEIRS.id, type: "files/folder", title: "-", shared_space },
      ],
      not_found: [],
    },
  });
  const crumbs = (el: HTMLElement) =>
    [...el.querySelectorAll("nav[aria-label=Breadcrumb] li")].map((li) =>
      li.textContent.trim(),
    );

  it.each([
    ["Robin › K/S", "Robin › K/S", "Robin › K/S's files"],
    [undefined, "Shared files", "Shared files"],
  ])(
    "the_space_of_somebody_else_is_named_%s",
    async (owner_name, above, alone) => {
      const theirs = space({ folders: [], itself: true, owner_name });
      const inside = open(`/folder/${YEAR.id}`, {
        ...folder(YEAR, [], [THEIRS, DOCS]),
        ...theirs,
      });
      await waitFor(() => {
        expect(crumbs(inside.el)).toEqual([above, "Documents", "2024"]);
      });
      const whole = open(`/folder/${THEIRS.id}`, {
        ...folder(THEIRS, [], []),
        ...theirs,
      });
      await waitFor(() => {
        expect(whole.ctx.calls.window).toContainEqual(["setTitle", alone]);
      });
      expect(whole.el.textContent).toContain(alone);
      expect(
        whole.el.querySelector("h1, h2, nav[aria-label=Breadcrumb]")
          ?.textContent,
      ).not.toContain("Home");
    },
  );

  it("a_shared_folder_that_is_called_home_keeps_its_name", async () => {
    const { el } = open(`/folder/${YEAR.id}`, {
      ...folder(YEAR, [], [THEIRS]),
      ...space(),
    });
    await waitFor(() => {
      expect(crumbs(el)).toEqual(["Home", "2024"]);
    });
  });

  it.each([
    ["its global id", DOCS.id],
    // The server's own links, such as a notice's, name it so.
    ["its UUID alone", pathId(DOCS.id)],
  ])("does_not_repeat_the_current_folder_when_path_includes_it, opened by %s", async (_, id) => {
    const { el } = open(
      `/folder/${id}`,
      folder(DOCS, [], [HOME_ROOT, DOCS]),
    );
    const nav = await waitFor(() => {
      const found = el.querySelector("nav[aria-label=Breadcrumb]");
      if (!found?.textContent.includes("Documents")) throw new Error("no crumbs");
      return found;
    });
    expect([...nav.querySelectorAll("li")].map((li) => li.textContent.trim()))
      .toEqual(["Home", "Documents"]);
  });

  it("sidebar_lists_spaces", async () => {
    const { el, ctx } = open("/", folder(HOME_ROOT, []));
    const family = await waitFor(() => {
      const found = [...el.querySelectorAll("nav[aria-label=Places] button")];
      expect(found.map((b) => b.textContent.trim())).toEqual([
        "Home",
        "Family",
        "Shared with me",
        "Paperwork",
        "Trash",
      ]);
      expect(found[0]?.getAttribute("aria-current")).toBe("page");
      return found[1];
    });
    if (!family) throw new Error("no Family");
    fireEvent.click(family);
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${FAMILY}`);
  });

  it("details_show_the_selected_item", async () => {
    const report = node(fileId(12), "report.pdf", {
      size: 2_500_000,
      media_type: "application/pdf",
    });
    const { el } = open(
      `/folder/${DOCS.id}`,
      folder(DOCS, [report], [HOME_ROOT]),
    );
    const row = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[data-node]");
      if (!found) throw new Error("no row");
      return found;
    });
    fireEvent.click(row);
    const toggle = el.querySelector<HTMLButtonElement>(
      "button[aria-label=Details]",
    );
    if (!toggle) throw new Error("no details toggle");
    fireEvent.click(toggle);
    await waitFor(() => {
      const details = el.querySelector("aside[aria-label=Details]");
      expect(details?.textContent).toContain("report.pdf");
      expect(details?.textContent).toContain("2.5 MB");
      expect(details?.textContent).toContain("application/pdf");
    });
  });

  it("tap_opens_on_a_touch_screen", async () => {
    window.matchMedia = (query: string) =>
      ({ matches: query === "(pointer: coarse)", media: query }) as MediaQueryList;
    cleanup.push(() => {
      window.matchMedia = (query: string) =>
        ({ matches: false, media: query }) as MediaQueryList;
    });
    const { el, ctx } = open(
      `/folder/${DOCS.id}`,
      folder(DOCS, [YEAR], [HOME_ROOT]),
    );
    const row = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[data-node]");
      if (!found) throw new Error("no row");
      return found;
    });
    fireEvent.click(row);
    expect(ctx.calls.navigate).toEqual([
      { path: `/folder/${YEAR.id}`, replace: false },
    ]);
  });

  it("named_folder_loads_without_spaces", async () => {
    const { el } = open(
      `/folder/${DOCS.id}`,
      folder(DOCS, [YEAR], [HOME_ROOT]),
      {},
    );
    await waitFor(() => {
      expect(names(el)).toEqual(["2024"]);
    });
  });

  it("retry_recovers_after_spaces_failed", async () => {
    let calls = 0;
    const { el } = open("/", folder(HOME_ROOT, [DOCS]), {
      [SPACES_PATH]: () => {
        calls += 1;
        return calls === 1
          ? Response.json(
              { type: "urn:stube:problem:internal", title: "Oops", status: 500 },
              { status: 500, headers: { "content-type": "application/problem+json" } },
            )
          : Response.json(SPACES[SPACES_PATH]);
      },
    });
    const retry = await waitFor(() => {
      const button = [...el.querySelectorAll("button")].find(
        (b) => b.textContent.trim() === "Try again",
      );
      if (!button) throw new Error("no retry");
      return button;
    });
    fireEvent.click(retry);
    await waitFor(() => {
      expect(names(el)).toEqual(["Documents"]);
    });
  });

  it("details_name_a_space_root_after_its_space", async () => {
    const { el } = open(`/folder/${FAMILY}`, folder(node(FAMILY, ""), []));
    await waitFor(() => {
      expect(el.textContent).toContain("This folder is empty");
    });
    const toggle = el.querySelector<HTMLButtonElement>("button[aria-label=Details]");
    if (!toggle) throw new Error("no details toggle");
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details] h2")?.textContent).toBe(
        "Family",
      );
    });
    const close = el.querySelector<HTMLButtonElement>(
      "aside button[aria-label='Close details']",
    );
    if (!close) throw new Error("no close button");
    fireEvent.click(close);
    await waitFor(() => {
      expect(el.querySelector("aside[aria-label=Details]")).toBeNull();
    });
  });
});
