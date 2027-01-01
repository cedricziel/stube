import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { detailOf, json, open, pageOf } from "./albums-helpers.ts";
import { A, day, label, viewer } from "./album-remove-helpers.ts";

vi.mock("../src/PhotoLinkBody.svelte", () => {
  throw new Error("no such chunk");
});

beforeAll(polyfillDialog);

describe("Share link when its part cannot be fetched", () => {
  it("says_so_in_the_dialog_and_still_closes", async () => {
    open(albumPath(A), {
      detail: () => json(detailOf(1)),
      assets: () => pageOf([day(1)]),
      other: (url) =>
        url.pathname === "/api/v1/authz/check"
          ? json({ allowed: true })
          : undefined,
    });
    const view = await viewer(1, label(1));
    await fireEvent.click(
      await within(view).findByRole("button", { name: "Share link" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "Share link" });

    expect((await within(dialog).findByRole("alert")).textContent).toContain(
      "This part could not be loaded",
    );
    within(dialog).getByRole("button", { name: "Reload" });
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Close" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Share link" })).toBeNull();
    });
  });
});
