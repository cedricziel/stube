import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { settle } from "./album-remove-helpers.ts";
import { album, asset, json, open, pageOf, photo } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(polyfillDialog);

/** A library of three photos whose adds leave `skipped` out. */
function server(skipped: readonly { id: string; reason: string }[]) {
  return open("/", {
    albums: () => pageOf([album(1)]),
    timeline: (url) =>
      url.pathname.endsWith("/buckets")
        ? json({ buckets: [{ key: "2026-07", count: 3, etag: '"a"' }] })
        : json({ items: [photo(1), photo(2), photo(3)] }),
    other: (url, init) => {
      if (init?.method !== "POST" || !url.pathname.endsWith("/assets"))
        return undefined;
      const { assets } = JSON.parse(init.body as string) as {
        assets: string[];
      };
      return json({
        added: assets.filter((id) => !skipped.some((one) => one.id === id)),
        skipped,
      });
    },
  });
}

const tiles = () => screen.findAllByRole("option");
const shown = () =>
  document.querySelector("[data-selection-note]")?.textContent ?? "";
const picked = () =>
  screen
    .getAllByRole("option")
    .map((tile, at) =>
      tile.getAttribute("aria-selected") === "true" ? at : -1,
    )
    .filter((at) => at >= 0);

/** Picks all three photos and adds them to the one album. */
async function addAll(): Promise<void> {
  const all = await tiles();
  await fireEvent.click(screen.getByRole("button", { name: "Select" }));
  for (const tile of all) await fireEvent.click(tile);
  await fireEvent.click(screen.getByRole("button", { name: "Add to album" }));
  const picker = await screen.findByRole(
    "dialog",
    { name: "Add to album" },
    { timeout: 5000 },
  );
  await fireEvent.click(
    await within(picker).findByRole("radio", { name: /Album 1/ }),
  );
  await fireEvent.click(within(picker).getByRole("button", { name: "Add" }));
}

describe("A partly failed add from the library", () => {
  it("keeps_the_photos_that_could_not_be_added_picked_and_says_how_many_worked", async () => {
    server([
      { id: asset(2), reason: "forbidden" },
      { id: asset(3), reason: "not-found" },
    ]);
    const status = recordStatus(pageStatus());

    await addAll();

    await waitFor(() => {
      expect(picked()).toEqual([1, 2]);
    });
    await settle();
    // The bar stands where the Library's "Select" was, so select mode is still on.
    expect(
      screen.getByRole("toolbar", { name: "Selection" }).textContent,
    ).toContain("2 selected");
    expect(status.stop().filter(Boolean).at(-1)).toBe(
      "Added 1 photo. 2 photos couldn't be added.",
    );
    // The status region is not drawn: the same words stand under the bar, until the choice changes.
    expect(shown()).toBe("Added 1 photo. 2 photos couldn't be added.");
    expect(
      document
        .querySelector("[data-selection-note]")
        ?.getAttribute("aria-hidden"),
    ).toBe("true");
    const [first] = await tiles();
    if (!first) throw new Error("no photos");
    await fireEvent.click(first);
    expect(shown()).toBe("");
  });

  it("shows_what_was_added_once_when_everything_worked", async () => {
    const app = server([]);
    const status = recordStatus(pageStatus());

    await addAll();

    await waitFor(() => {
      expect(app.ctx.calls.toast.map((toast) => toast.message)).toEqual([
        "Added 3 photos.",
      ]);
    });
    await settle();
    // The host's notice is read out itself, so the page's own region says nothing of it.
    expect(status.stop()).not.toContain("Added 3 photos.");
    expect(shown()).toBe("");
  });

  it("ends_select_mode_when_the_rest_was_already_there", async () => {
    server([{ id: asset(2), reason: "already-present" }]);

    await addAll();

    await waitFor(() => {
      expect(screen.queryByRole("toolbar", { name: "Selection" })).toBeNull();
    });
  });
});
