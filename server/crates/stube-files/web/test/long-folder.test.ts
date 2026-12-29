import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  HOME_CHANGES,
  NO_CHANGES,
  SETTINGS,
  SPACES,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  longFolder,
  node,
  nodePath,
  problem,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const file = (i: number, name = `file-${String(i).padStart(4, "0")}.txt`) =>
  node(fileId(1000 + i), name, { size: 10_000 - i });
const files = (n: number) => Array.from({ length: n }, (_, i) => file(i));

const mounted: { unmount(): unknown }[] = [];
afterEach(async () => {
  for (const handle of mounted.splice(0)) await handle.unmount();
  document.body.replaceChildren();
});

function open(api: Record<string, unknown>, route = `/folder/${HOME}`) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({ route, api: { ...SPACES, ...api } });
  mounted.push(mount(el, ctx));
  const pages = () =>
    ctx.calls.api.filter((call) => call.includes("/children?"));
  return { el, ctx, pages, ui: within(el) };
}

const listOf = (el: HTMLElement): Promise<HTMLElement> =>
  waitFor(() => {
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list?.querySelector("[data-node]")) throw new Error("no rows");
    return list;
  });
const names = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("[role=option]")]
    .sort(
      (a, b) =>
        Number(a.getAttribute("aria-posinset")) -
        Number(b.getAttribute("aria-posinset")),
    )
    .map((row) => row.querySelector(".name")?.textContent ?? "");
/** Scrolls to row `index`; rows are 48 px high. */
function scrollTo(list: HTMLElement, index: number): void {
  list.scrollTop = index * 48;
  fireEvent.scroll(list);
}
const summary = (el: HTMLElement) =>
  el.querySelector("[data-summary]")?.textContent;
/** Long enough for any request that would have been made to be made. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

describe("a long folder", () => {
  it("opening_it_asks_for_one_page", async () => {
    const { el, pages } = open(longFolder(ROOT, () => files(1000)));

    await listOf(el);
    await settle();

    expect(pages()).toEqual([childrenPath(HOME)]);
    expect(summary(el)).toBe("200+ items");
    // A screen reader is not told that the loaded rows are all there are.
    expect(
      el.querySelector("[role=option]")?.getAttribute("aria-setsize"),
    ).toBe("-1");
  });

  it("the_first_page_waits_for_nothing_but_the_folder", async () => {
    let release = (): void => undefined;
    const api = longFolder(ROOT, () => files(1000));
    const { el, ctx } = open({
      ...api,
      [childrenPath(HOME)]: () =>
        new Promise((resolve) => {
          release = () => {
            resolve((api[childrenPath(HOME)] as () => Response)());
          };
        }),
    });

    // Details and path are asked for beside the page, not after it.
    await waitFor(() => {
      expect(ctx.calls.api.some((call) => call.endsWith("/path"))).toBe(true);
    });
    release();
    await listOf(el);
  });

  it("scrolling_near_the_end_loads_the_next_page_until_the_last", async () => {
    const { el, pages } = open(longFolder(ROOT, () => files(450)));
    const list = await listOf(el);

    scrollTo(list, 190);
    await waitFor(() => {
      expect(summary(el)).toBe("400+ items");
    });
    await settle();
    expect(pages()).toHaveLength(2);

    scrollTo(list, 390);
    await waitFor(() => {
      expect(summary(el)).toBe("450 items");
    });
    scrollTo(list, 449);
    await settle();
    expect(pages()).toHaveLength(3);
    expect(names(el).at(-1)).toBe("file-0449.txt");
    expect(
      el.querySelector("[role=option]")?.getAttribute("aria-setsize"),
    ).toBe("450");
  });

  it("a_page_that_fails_keeps_the_rows_and_offers_to_try_again", async () => {
    const api = longFolder(ROOT, () => files(300));
    const second = childrenPath(HOME, "&cursor=c200");
    let broken = true;
    const { el, ui, pages } = open({
      ...api,
      [second]: () =>
        broken
          ? problem(503, "urn:stube:problem:unavailable")
          : (api[second] as () => Response)(),
    });
    const list = await listOf(el);

    scrollTo(list, 190);
    const again = await ui.findByRole("button", { name: "Try again" });
    expect(names(el).length).toBeGreaterThan(0);
    // It is not asked for again by itself.
    scrollTo(list, 180);
    await settle();
    expect(pages()).toHaveLength(2);

    broken = false;
    fireEvent.click(again);
    await waitFor(() => {
      expect(summary(el)).toBe("300 items");
    });
    expect(ui.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("pages_of_hidden_files_alone_do_not_stop_it", async () => {
    const hidden = Array.from({ length: 450 }, (_, i) =>
      file(i, `.dot-${String(i).padStart(4, "0")}`),
    );
    const { el, pages } = open(
      longFolder(ROOT, () => [...hidden, file(900, "seen.txt")]),
    );

    await listOf(el);

    expect(names(el)).toEqual(["seen.txt"]);
    expect(pages()).toHaveLength(3);
  });

  it("the_server_sorts_and_starts_again_from_the_first_page", async () => {
    const { el, ui, pages } = open(longFolder(ROOT, () => files(1000)));
    const list = await listOf(el);
    scrollTo(list, 190);
    await waitFor(() => {
      expect(pages()).toHaveLength(2);
    });

    fireEvent.click(ui.getByRole("button", { name: "Sort by size" }));

    // The smallest of all, which was not among the loaded rows.
    await waitFor(() => {
      expect(names(el)[0]).toBe("file-0999.txt");
    });
    await settle();
    expect(pages().slice(2)).toEqual([
      childrenPath(HOME).replace("sort=name", "sort=size"),
    ]);
    expect(list.scrollTop).toBe(0);
  });

  it("select_all_loads_the_rest_first_and_selects_every_item", async () => {
    const { el, pages } = open(longFolder(ROOT, () => files(1000)));
    const list = await listOf(el);

    fireEvent.keyDown(list, { key: "a", ctrlKey: true });

    // Nothing is selected while the folder is only partly there.
    await waitFor(() => {
      expect(summary(el)).toMatch(/^Loading all items, \d+ so far$/);
    });
    expect(el.querySelector("[aria-selected=true]")).toBeNull();
    await waitFor(() => {
      expect(summary(el)).toBe("1000 items · 1000 selected");
    });
    expect(pages()).toHaveLength(5);
  });

  it("select_all_can_be_cancelled_and_selects_nothing", async () => {
    let release = (): void => undefined;
    const api = longFolder(ROOT, () => files(1000));
    const next = `${childrenPath(HOME)}&cursor=c200`;
    const { el, ui, pages } = open({
      ...api,
      [next]: async (request: Request) => {
        await new Promise<void>((resolve) => (release = resolve));
        return (api[next] as (request: Request) => Response)(request);
      },
    });
    const list = await listOf(el);
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });

    fireEvent.click(await ui.findByRole("button", { name: "Cancel" }));
    release();

    await waitFor(() => {
      expect(summary(el)).toBe("400+ items");
    });
    expect(pages()).toHaveLength(2);
  });

  it("a_folder_of_one_page_is_sorted_here_as_people_count", async () => {
    const { el, ui, pages } = open(
      folder(ROOT, [file(1, "Scan 10.pdf"), file(2, "Scan 2.pdf")]),
    );

    await listOf(el);
    expect(names(el)).toEqual(["Scan 2.pdf", "Scan 10.pdf"]);
    fireEvent.click(ui.getByRole("button", { name: "Sort by name" }));
    await waitFor(() => {
      expect(names(el)).toEqual(["Scan 10.pdf", "Scan 2.pdf"]);
    });
    expect(pages()).toHaveLength(1);
  });

  it("leaving_the_folder_cancels_its_next_page", async () => {
    const other = node(folderId(7), "Other");
    const api = longFolder(ROOT, () => files(1000));
    let signal: AbortSignal | undefined;
    const { el, ctx } = open({
      ...api,
      ...folder(other, [file(1, "there.txt")], [ROOT]),
      [childrenPath(HOME, "&cursor=c200")]: (request: Request) => {
        signal = request.signal;
        return new Promise(() => undefined);
      },
    });
    const list = await listOf(el);
    scrollTo(list, 190);
    await waitFor(() => {
      expect(signal).toBeDefined();
    });

    ctx.navigate(`/folder/${other.id}`);

    await waitFor(() => {
      expect(names(el)).toEqual(["there.txt"]);
    });
    expect(signal?.aborted).toBe(true);
  });

  it("going_back_shows_the_rows_of_before_at_the_old_place", async () => {
    const other = node(folderId(7), "Other");
    const { el, ctx, pages } = open({
      ...longFolder(ROOT, () => files(1000)),
      ...folder(other, [file(1, "there.txt")], [ROOT]),
    });
    scrollTo(await listOf(el), 190);
    await waitFor(() => {
      expect(summary(el)).toBe("400+ items");
    });
    scrollTo(await listOf(el), 300);
    ctx.navigate(`/folder/${other.id}`);
    await waitFor(() => {
      expect(names(el)).toEqual(["there.txt"]);
    });
    const before = pages().length;

    ctx.navigate(`/folder/${HOME}`);

    await waitFor(() => {
      expect(names(el)).toContain("file-0300.txt");
    });
    expect((await listOf(el)).scrollTop).toBe(300 * 48);
    expect(pages()).toHaveLength(before);
  });

  it("a_long_selection_goes_to_the_trash_a_few_at_a_time_and_once", async () => {
    const rows = files(1000);
    let running = 0;
    let most = 0;
    const trash = async () => {
      most = Math.max(most, ++running);
      await new Promise((resolve) => setTimeout(resolve));
      running -= 1;
      return new Response(null, { status: 204 });
    };
    const { el, ctx } = open({
      ...longFolder(ROOT, () => rows),
      ...Object.fromEntries(
        rows.map((row) => [
          `DELETE /api/files/v1/nodes/${row.id.split(":").at(-1) ?? ""}`,
          trash,
        ]),
      ),
    });
    const list = await listOf(el);
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await waitFor(() => {
      expect(summary(el)).toBe("1000 items · 1000 selected");
    });

    fireEvent.keyDown(list, { key: "Delete" });
    await waitFor(() => {
      expect(summary(el)).toBe("Moving 1000 items to the trash");
    });
    fireEvent.keyDown(list, { key: "Delete" });

    await waitFor(
      () => {
        expect(ctx.calls.toast.at(-1)?.message).toBe(
          "1000 items moved to the trash.",
        );
      },
      { timeout: 5000 },
    );
    expect(most).toBe(4);
    expect(
      ctx.calls.api.filter((call) => call.startsWith("DELETE")),
    ).toHaveLength(1000);
  });

  it("kept_rows_wait_until_the_server_confirms_access", async () => {
    const other = node(folderId(7), "Other");
    const api = longFolder(ROOT, () => files(1000));
    let revoked = false;
    const { el, ctx, ui } = open({
      ...api,
      ...folder(other, [file(1, "there.txt")], [ROOT]),
      [nodePath(HOME)]: () =>
        revoked
          ? problem(404, "urn:stube:problem:not-found", "This folder is gone")
          : Response.json(ROOT),
    });
    await listOf(el);
    ctx.navigate(`/folder/${other.id}`);
    await waitFor(() => {
      expect(names(el)).toEqual(["there.txt"]);
    });
    revoked = true;

    ctx.navigate(`/folder/${HOME}`);

    await ui.findByText("This folder is gone");
    expect(names(el)).toEqual([]);
  });

  it("what_changed_while_away_shows_on_the_way_back", async () => {
    const other = node(folderId(7), "Other");
    let rows = files(300);
    let gone: string[] = [];
    const { el, ctx, pages } = open({
      ...longFolder(ROOT, () => rows),
      ...folder(other, [file(1, "there.txt")], [ROOT]),
      [HOME_CHANGES]: () => Response.json({ ...NO_CHANGES, destroyed: gone }),
    });
    await listOf(el);
    ctx.navigate(`/folder/${other.id}`);
    await waitFor(() => {
      expect(names(el)).toEqual(["there.txt"]);
    });
    gone = [file(0).id];
    rows = rows.slice(1);
    const before = pages().length;

    ctx.navigate(`/folder/${HOME}`);

    await waitFor(() => {
      expect(names(el)[0]).toBe("file-0001.txt");
    });
    expect(pages()).toHaveLength(before);
  });

  it("an_upload_deep_in_the_list_costs_two_requests_and_keeps_the_place", async () => {
    let rows = files(1000);
    let changed = false;
    const { el, ctx } = open({
      ...longFolder(ROOT, () => rows),
      [HOME_CHANGES]: () =>
        Response.json({
          ...NO_CHANGES,
          created: changed ? [fileId(5000)] : [],
        }),
    });
    const list = await listOf(el);
    scrollTo(list, 190);
    await waitFor(() => {
      expect(summary(el)).toBe("400+ items");
    });
    scrollTo(list, 0);
    const before = ctx.calls.api.length;

    rows = [...rows, file(4000, "a-new.txt")];
    changed = true;
    Object.defineProperty(document, "hidden", {
      configurable: true,
      value: false,
    });
    document.dispatchEvent(new Event("visibilitychange"));

    await waitFor(() => {
      expect(names(el)[0]).toBe("a-new.txt");
    });
    expect(summary(el)).toBe("401+ items");
    expect(ctx.calls.api.slice(before)).toEqual([
      HOME_CHANGES,
      expect.stringContaining("/children/placed?ids="),
    ]);
    expect(el.querySelector("[role=listbox]")).toBe(list);
  });

  it("a_new_name_that_belongs_behind_the_loaded_rows_is_said", async () => {
    let rows = files(1000);
    const first = file(0);
    const { el, ui, ctx, pages } = open({
      ...longFolder(ROOT, () => rows),
      [nodePath(first.id)]: first,
      [nodePath(first.id).replace("GET", "PATCH")]: () => {
        rows = rows.map((row) =>
          row.id === first.id ? { ...row, name: "z.txt" } : row,
        );
        return Response.json(rows[0]);
      },
    });
    const list = await listOf(el);
    fireEvent.click(await ui.findByText("file-0000.txt"));
    fireEvent.keyDown(list, { key: "F2" });
    const field = await waitFor(() => {
      const found = el.querySelector<HTMLInputElement>("dialog[open] input");
      if (!found) throw new Error("no name field");
      return found;
    });
    fireEvent.input(field, { target: { value: "z.txt" } });
    fireEvent.click(ui.getByRole("button", { name: "Rename" }));

    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "z.txt is further down the list now.",
      );
    });
    expect(names(el)[0]).toBe("file-0001.txt");
    expect(pages()).toHaveLength(1);
    expect(ui.queryByRole("dialog")).toBeNull();
  });

  it("scrolling_asks_nothing_about_the_folder_again", async () => {
    const { el, ctx } = open({
      ...longFolder(ROOT, () => files(1000)),
      "GET /api/v1/ui/manifest": { modules: [] },
    });
    const list = await listOf(el);
    await settle();
    const before = ctx.calls.api.length;

    scrollTo(list, 190);
    await waitFor(() => {
      expect(summary(el)).toBe("400+ items");
    });
    await settle();

    expect(ctx.calls.api.slice(before)).toEqual([
      childrenPath(HOME, "&cursor=c200"),
    ]);
  });

  it("the_chosen_sort_of_the_settings_is_asked_of_the_server", async () => {
    const { el } = open({
      ...longFolder(ROOT, () => files(1000)),
      [SETTINGS]: {
        household: {},
        account: { default_view: "list", sort: "size", show_hidden: false },
      },
    });

    await listOf(el);

    await waitFor(() => {
      expect(names(el)[0]).toBe("file-0999.txt");
    });
  });
});
