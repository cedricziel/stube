import type { ApiAccess } from "@stube/sdk";
import { expect, it, vi } from "vitest";
import type { FileNode } from "../src/api.ts";
import { Listing } from "../src/listing.ts";
import {
  HOME,
  fileId,
  filesContext,
  folderId,
  longFolder,
  node,
} from "./fixtures.ts";

const PAGES = 3;

/** A folder of three pages whose requests wait until they are answered. */
function slowFolder() {
  const asked: { page: number; signal: AbortSignal; answer: () => void }[] = [];
  const fetch = (path: string, init?: RequestInit): Promise<Response> =>
    new Promise((resolve, reject) => {
      const page = Number(/cursor=c(\d)/.exec(path)?.[1] ?? 0);
      const signal = init?.signal ?? new AbortController().signal;
      signal.addEventListener("abort", () => {
        reject(new DOMException("Aborted", "AbortError"));
      });
      asked.push({
        page,
        signal,
        answer: () => {
          resolve(
            Response.json({
              items: [node(fileId(page), `file-${String(page)}`)],
              next_cursor: page + 1 < PAGES ? `c${String(page + 1)}` : null,
              state: "s1",
            }),
          );
        },
      });
    });
  const listing = new Listing(
    { fetch } as unknown as ApiAccess,
    HOME,
    { sort: "name", descending: false },
    new AbortController().signal,
    () => undefined,
  );
  return { asked, listing };
}
/** Long enough for a request that must not be made to show up. */
const turn = () => new Promise((resolve) => setTimeout(resolve, 5));
const requests = (asked: readonly unknown[], count: number) =>
  vi.waitFor(() => {
    expect(asked).toHaveLength(count);
  });

it("uploads_that_finish_during_a_refresh_share_the_next_one", async () => {
  const { asked, listing } = slowFolder();
  const start = listing.start();
  asked[0]?.answer();
  await start;

  const refreshes = [listing.refresh(), listing.refresh(), listing.refresh()];
  await turn();
  expect(asked).toHaveLength(2);
  asked[1]?.answer();
  await requests(asked, 3);

  expect(asked[1]?.signal.aborted).toBe(false);
  asked[2]?.answer();
  await Promise.all(refreshes);
  expect(asked).toHaveLength(3);
});

it("a_refresh_waits_for_the_page_a_person_scrolled_to", async () => {
  const { asked, listing } = slowFolder();
  const start = listing.start();
  asked[0]?.answer();
  await start;

  void listing.more();
  const refresh = listing.refresh();
  await turn();
  expect(asked.map(({ page }) => page)).toEqual([0, 1]);
  asked[1]?.answer();
  await requests(asked, 3);
  expect(asked[1]?.signal.aborted).toBe(false);
  asked[2]?.answer();
  await requests(asked, 4);
  asked[3]?.answer();
  await refresh;

  expect(asked.map(({ page }) => page)).toEqual([0, 1, 0, 1]);
  expect(listing.listed.items).toHaveLength(2);
  expect(listing.listed.more).toBe("idle");
});

const file = (n: number) =>
  node(fileId(1000 + n), `file-${String(n).padStart(4, "0")}`);
const files = (n: number) => Array.from({ length: n }, (_, i) => file(i));
const listedNames = (listing: Listing) =>
  listing.listed.items.map(({ name }) => name);

/** `rows` with `pages` pages loaded; `now` changes what the server holds. */
async function loaded(rows: readonly FileNode[], pages = 1) {
  let current = rows;
  const ctx = filesContext({ api: longFolder(node(HOME, ""), () => current) });
  const listing = new Listing(
    ctx.api,
    HOME,
    { sort: "name", descending: false },
    ctx.signal,
    () => undefined,
  );
  await listing.start(pages);
  const before = ctx.calls.api.length;
  return {
    listing,
    now: (next: readonly FileNode[]) => (current = next),
    requests: () => ctx.calls.api.slice(before),
  };
}

it("new_rows_that_follow_one_another_go_where_the_server_lists_them", async () => {
  const { listing, now, requests } = await loaded(files(1000), 2);
  const first = node(fileId(1), "a");
  const second = node(fileId(2), "file-0100b");
  const third = node(fileId(3), "file-0100c");
  now([...files(1000), third, first, second]);

  const done = await listing.update([third.id, second.id, first.id], [], "s2");

  expect(done).toBe(true);
  expect(requests()).toHaveLength(1);
  expect(listedNames(listing).slice(0, 2)).toEqual(["a", "file-0000"]);
  expect(listedNames(listing).slice(101, 105)).toEqual([
    "file-0100",
    "file-0100b",
    "file-0100c",
    "file-0101",
  ]);
  expect(listing.listed.state).toBe("s2");
});

it("rows_that_were_renamed_moved_away_or_deleted_follow", async () => {
  const [zero, one, two, ...rest] = files(300) as [
    FileNode,
    FileNode,
    FileNode,
    ...FileNode[],
  ];
  const { listing, now } = await loaded([zero, one, two, ...rest]);
  now([{ ...zero, name: "file-0005b" }, ...rest]);

  await listing.update([zero.id, one.id], [two.id]);

  expect(listedNames(listing).slice(0, 4)).toEqual([
    "file-0003",
    "file-0004",
    "file-0005",
    "file-0005b",
  ]);
  expect(listing.listed.items).toHaveLength(198);
});

it("a_row_after_the_loaded_ones_comes_once_with_its_page", async () => {
  const { listing, now } = await loaded(files(300));
  const last = node(fileId(1), "z");
  now([...files(300), last]);

  expect(await listing.update([last.id], [])).toBe(true);
  expect(listing.has(last.id)).toBe(false);
  await listing.more();

  expect(listedNames(listing).at(-1)).toBe("z");
  expect(listing.listed.items).toHaveLength(301);
});

it("a_row_beside_one_that_is_not_known_yet_is_placed_in_the_next_round", async () => {
  const { listing, now } = await loaded(files(300));
  const [first, second] = [node(fileId(1), "a"), node(fileId(2), "b")];
  now([first, second, ...files(300)]);

  // The change that made `first` is only told in the next round.
  await listing.update([second.id], []);
  expect(listing.has(second.id)).toBe(false);
  await listing.update([first.id], []);

  expect(listedNames(listing).slice(0, 3)).toEqual(["a", "b", "file-0000"]);
});

it("an_unknown_place_in_a_complete_list_asks_for_a_refresh", async () => {
  const { listing, now } = await loaded(files(3));
  const [first, second] = [node(fileId(1), "a"), node(fileId(2), "b")];
  now([first, second, ...files(3)]);

  expect(await listing.update([second.id], [])).toBe(false);
});

it("more_changes_than_a_refresh_would_cost_ask_for_one", async () => {
  const { listing, requests } = await loaded(files(300));

  const many = files(300).map(({ id }) => id);

  expect(await listing.update(many, [])).toBe(false);
  expect(requests()).toEqual([]);
});

it("the_count_of_a_listed_folder_follows_a_change_elsewhere", async () => {
  const inbox = node(folderId(5), "Inbox", { child_count: { shown: 1 } });
  const { listing, now } = await loaded([inbox, ...files(3)]);
  now([{ ...inbox, child_count: { shown: 2 } }, ...files(3)]);

  await listing.update([fileId(9)], []);

  expect(listing.listed.items[0]?.child_count).toEqual({ shown: 2 });
});

it("updates_that_wait_for_a_page_all_finish_and_list_each_row_once", async () => {
  const { listing, now, requests } = await loaded(files(300));
  const early = node(fileId(1), "file-0100b");
  const late = node(fileId(2), "file-0250b");
  now([...files(300), early, late]);

  // The page answers with `late` too, before the updates ask for its place.
  const page = listing.more();
  const updates = [
    listing.update([late.id], []),
    listing.update([early.id, late.id], []),
  ];
  await page;

  expect(await Promise.all(updates)).toEqual([true, true]);
  expect(requests()).toHaveLength(3);
  expect(listedNames(listing)).toEqual(
    [...files(300), early, late].map(({ name }) => name).sort(),
  );
});

it("ids_are_looked_up_in_the_folder_when_their_rows_are_not_loaded", async () => {
  const { listing, requests } = await loaded(files(300));
  const elsewhere = fileId(9);

  const here = await listing.holds([file(1).id, file(290).id, elsewhere]);

  expect([...here]).toEqual([file(1).id, file(290).id]);
  expect(requests()).toEqual([expect.stringContaining("/children/placed?")]);
  // Loaded rows answer for themselves.
  await listing.holds([file(1).id]);
  expect(requests()).toHaveLength(1);
});

it("a_row_that_is_not_in_the_folder_loads_no_page", async () => {
  const { listing, requests } = await loaded(files(1000));

  expect(await listing.seek(fileId(9))).toBe(false);
  expect(requests()).toHaveLength(1);
  expect(await listing.seek(file(500).id)).toBe(true);
  expect(listing.listed.items).toHaveLength(600);
});

it("a_new_sort_during_an_update_wins", async () => {
  const { listing } = await loaded(files(300));

  const update = listing.update([file(1).id], []);
  await listing.reorder({ sort: "name", descending: true });

  expect(await update).toBe(true);
  expect(listedNames(listing)[0]).toBe("file-0299");
});
