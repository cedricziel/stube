import type { ApiAccess } from "@stube/sdk";
import { expect, it } from "vitest";
import { Listing } from "../src/listing.ts";
import { HOME, fileId, node } from "./fixtures.ts";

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
const turn = () => new Promise((resolve) => setTimeout(resolve, 5));

it("uploads_that_finish_during_a_refresh_share_the_next_one", async () => {
  const { asked, listing } = slowFolder();
  const start = listing.start();
  asked[0]?.answer();
  await start;

  const refreshes = [listing.refresh(), listing.refresh(), listing.refresh()];
  await turn();
  expect(asked).toHaveLength(2);
  asked[1]?.answer();
  await turn();

  expect(asked).toHaveLength(3);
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
  await turn();
  expect(asked[1]?.signal.aborted).toBe(false);
  asked[2]?.answer();
  await turn();
  asked[3]?.answer();
  await refresh;

  expect(asked.map(({ page }) => page)).toEqual([0, 1, 0, 1]);
  expect(listing.listed.items).toHaveLength(2);
  expect(listing.listed.more).toBe("idle");
});
