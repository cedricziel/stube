import { expect, it } from "vitest";
import { screen } from "@testing-library/svelte";
import { json, open } from "./albums-helpers.ts";

/** What the page says of mounted folders while the server answers `mounted`. */
async function line(mounted: unknown): Promise<string | undefined> {
  let asked = false;
  open("/", {
    other: (url) => {
      if (url.pathname !== "/api/photos/v1/status") return undefined;
      asked = true;
      return json({ intelligence: null, mounted });
    },
  });
  // The line is fetched beside the timeline, which takes a while on a loaded machine.
  await expect.poll(() => asked, { timeout: 5000 }).toBe(true);
  await new Promise((done) => setTimeout(done, 20));
  return screen
    .queryByText(/mounted folders/)
    ?.textContent.trim()
    .replace(/\s+/g, " ");
}

it("tells who manages the household how far Photos is with mounted folders", async () => {
  expect(
    await line({ total: 1204, waiting: 1084, waits_for_room: false }),
  ).toBe(
    "Photos has read 120 of 1,204 photos and videos from mounted folders.",
  );
});

it("says why the photos wait when the server is almost full", async () => {
  expect(await line({ total: 1204, waiting: 1084, waits_for_room: true })).toBe(
    "Photos has read 120 of 1,204 photos and videos from mounted folders. " +
      "The server is almost full. Photos goes on when there is more room.",
  );
});

it("says nothing when all are read, or to a member", async () => {
  expect(
    await line({ total: 1204, waiting: 0, waits_for_room: false }),
  ).toBeUndefined();
  document.body.replaceChildren();
  expect(await line(null)).toBeUndefined();
});
