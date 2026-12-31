import type { ApiAccess } from "@stube/sdk";
import { waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import type { FileNode } from "../../src/api.ts";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  HOME_CHANGES,
  NO_CHANGES,
  SPACES,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  pathPath,
  searchHit,
  searchKey,
  page as pageOf,
} from "../../test/fixtures.ts";
import { fakeServer, fileOf } from "../../test/upload-server.ts";

/** The proof of files-long-folders (task 3.2): 20,000 files, 200 a page. */
const COUNT = 20_000;
const PAGE = 200;
const ROOT = node(HOME, "");
const LONG = node(folderId(3), "Scans");
const FRESH = node(fileId(90_000), "scan-00000b.pdf");
let files: readonly FileNode[] = [];
const file = (index: number): FileNode => {
  const found = files[index];
  if (!found) throw new Error(`no file ${String(index)}`);
  return found;
};

beforeAll(() => {
  files = Array.from({ length: COUNT }, (_, i) =>
    node(fileId(100_000 + i), `scan-${String(i).padStart(5, "0")}.pdf`),
  );
});

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

async function open(route = `/folder/${LONG.id}`) {
  await page.viewport(1000, 600);
  const box = document.createElement("div");
  box.style.cssText =
    "display: grid; grid-template-rows: minmax(0, 1fr); height: 100vh";
  const el = document.createElement("div");
  box.append(el);
  document.body.replaceChildren(box);
  document.body.style.margin = "0";

  let rows = files;
  let uploaded = false;
  const server = fakeServer();
  server.onRequest = (method, path) => {
    if (method === "POST" && path === "/api/files/v1/files") {
      rows = [...files.slice(0, 1), FRESH, ...files.slice(1)];
      uploaded = true;
      return Response.json({ id: FRESH.id, name: FRESH.name }, { status: 201 });
    }
    return undefined;
  };
  const pages: Record<string, unknown> = {};
  for (let from = 0; from <= COUNT; from += PAGE)
    pages[childrenPath(LONG.id, from === 0 ? "" : `&cursor=c${String(from)}`)] =
      () =>
        Response.json({
          items: rows.slice(from, from + PAGE),
          next_cursor:
            from + PAGE < rows.length ? `c${String(from + PAGE)}` : null,
          state: "s1",
        });
  const deep = file(3_000);
  const ctx = filesContext({
    route,
    api: {
      ...SPACES,
      ...folder(ROOT, [LONG]),
      ...folder(LONG, [], [ROOT]),
      ...pages,
      [`GET /api/files/v1/folders/${LONG.id.split(":").at(-1) ?? ""}/children/placed`]:
        (request: Request) => {
          const ids = new URL(request.url).searchParams.get("ids")?.split(",");
          return Response.json({
            items: rows.flatMap((row, i) =>
              ids?.some((id) => row.id.endsWith(id))
                ? [{ ...row, previous: rows[i - 1]?.id ?? null }]
                : [],
            ),
          });
        },
      [HOME_CHANGES]: () =>
        Response.json({ ...NO_CHANGES, created: uploaded ? [FRESH.id] : [] }),
      [searchKey({ q: "scan" })]: pageOf([searchHit(deep.id, deep.name)]),
      [pathPath(deep.id)]: { items: [ROOT, LONG] },
    },
  });
  const api: ApiAccess = {
    ...ctx.api,
    fetch: (path, init) =>
      path.startsWith("/api/v1/uploads") ||
      (init?.method === "POST" && path === "/api/files/v1/files")
        ? server.api.fetch(path, init)
        : ctx.api.fetch(path, init),
  };
  const handle = mount(el, { ...ctx, api });
  cleanup.push(() => handle.unmount());
  const list = () => {
    const found = el.querySelector<HTMLElement>("[role=listbox]");
    if (!found?.querySelector("[data-node]")) throw new Error("no rows");
    return found;
  };
  const listed = () =>
    ctx.calls.api.filter((call) => call.startsWith(childrenPath(LONG.id)));
  const summary = () => el.querySelector("[data-summary]")?.textContent;
  return { el, ctx, list, listed, summary, deep };
}

/** Whether the row of `id` is drawn inside the list's box. */
function inView(list: HTMLElement, id: string): boolean {
  const row = list
    .querySelector(`[data-node="${id}"]`)
    ?.getBoundingClientRect();
  const view = list.getBoundingClientRect();
  return !!row && row.bottom > view.top && row.top < view.bottom;
}

it("opening_asks_for_one_page_and_scrolling_for_one_more_each_time", async () => {
  const { list, listed, summary } = await open();
  await waitFor(list);
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(listed()).toHaveLength(1);

  for (let read = 2; read <= COUNT / PAGE; read += 1) {
    list().scrollTop = list().scrollHeight;
    await waitFor(() => {
      expect(listed()).toHaveLength(read);
      expect(summary()).toBe(
        read * PAGE < COUNT
          ? `${String(read * PAGE)}+ items`
          : `${String(COUNT)} items`,
      );
    });
  }
  list().scrollTop = list().scrollHeight;
  await waitFor(() => {
    expect(inView(list(), file(COUNT - 1).id)).toBe(true);
  });
  expect(new Set(listed()).size).toBe(COUNT / PAGE);
}, 60_000);

it("select_all_takes_every_file_and_reads_each_page_once", async () => {
  const { list, listed, summary } = await open();
  (await waitFor(list)).focus();

  await userEvent.keyboard("{Control>}a{/Control}");

  await waitFor(
    () => {
      expect(summary()).toBe(
        `${String(COUNT)} items · ${String(COUNT)} selected`,
      );
    },
    { timeout: 50_000 },
  );
  expect(listed()).toHaveLength(COUNT / PAGE);
}, 60_000);

it("an_upload_while_deep_in_the_list_reads_no_page", async () => {
  const { el, ctx, list, listed, summary } = await open();
  await waitFor(list);
  for (const read of [2, 3, 4]) {
    list().scrollTop = list().scrollHeight;
    await waitFor(() => {
      expect(summary()).toBe(`${String(read * PAGE)}+ items`);
    });
  }
  list().scrollTop = 500 * 48;
  await waitFor(() => {
    expect(inView(list(), file(502).id)).toBe(true);
  });
  const before = ctx.calls.api.length;

  const root = el.querySelector(".files");
  if (!root) throw new Error("no window root");
  // Chromium gives an event made by a script no files, so they are put on it.
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(paste, "clipboardData", {
    value: { items: [], files: [fileOf(FRESH.name, 3)] },
  });
  root.dispatchEvent(paste);

  await waitFor(() => {
    expect(summary()).toBe("801+ items");
  });
  const asked = ctx.calls.api
    .slice(before)
    .filter((call) => /\/(?:children|changes)/.test(call));
  expect(
    asked.filter((call) => call.includes("/children/placed?")),
  ).toHaveLength(1);
  expect(listed()).toHaveLength(4);
  expect(list().scrollTop).toBe(500 * 48);
});

it("a_search_hit_deep_in_the_folder_is_selected_and_in_view", async () => {
  const { el, list, listed, deep } = await open("/search?q=scan");
  const show = `[aria-label="Show ${deep.name} in its folder"]`;
  await waitFor(() => {
    expect(el.querySelector(show)).not.toBeNull();
    expect(el.querySelector(".result .detail")).not.toBeNull();
  });
  el.querySelector<HTMLElement>(show)?.click();

  await waitFor(
    () => {
      expect(inView(list(), deep.id)).toBe(true);
      expect(
        list()
          .querySelector("[aria-selected=true] [data-node]")
          ?.getAttribute("data-node"),
      ).toBe(deep.id);
    },
    { timeout: 20_000 },
  );
  // No further than the page of the hit, and the one the list keeps ahead.
  expect(listed().length).toBeLessThanOrEqual(17);
}, 30_000);
