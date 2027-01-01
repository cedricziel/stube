import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import type { AlbumSummary, PickerOutcome } from "../src/albums.ts";
import { album, pageOf } from "./albums-helpers.ts";
import {
  add,
  dialog,
  mountPicker,
  radios,
  world,
} from "./album-picker-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

type Submit = (chosen: AlbumSummary) => Promise<PickerOutcome>;
const create = async (title = "Holiday") => {
  await fireEvent.click(
    within(dialog()).getByRole("button", { name: "New album" }),
  );
  const form = await screen.findByRole("dialog", { name: "New album" });
  await fireEvent.input(within(form).getByRole("textbox", { name: "Title" }), {
    target: { value: title },
  });
  await fireEvent.click(
    within(form).getByRole("button", { name: "Create album" }),
  );
};
const gone = (): Promise<PickerOutcome> =>
  Promise.resolve({
    ok: false,
    message: "That album isn't available any more",
    refresh: true,
  });

describe("AlbumPicker and the album a create made", () => {
  it("an_album_a_refresh_no_longer_lists_is_not_listed_again", async () => {
    const { api } = world();
    const onsubmit = vi.fn<Submit>(gone);
    mountPicker(api, onsubmit);
    await screen.findByRole("radio", { name: /Album 1/ });

    await create();

    await within(dialog()).findByText("That album isn't available any more");
    await waitFor(() => {
      expect(radios()).toHaveLength(2);
    });
    expect(screen.queryByRole("radio", { name: /Holiday/ })).toBeNull();
    expect(radios().some((radio) => (radio as HTMLInputElement).checked)).toBe(
      false,
    );
    expect((add() as HTMLButtonElement).disabled).toBe(true);
  });

  it("an_album_made_while_the_list_was_read_is_listed_when_that_read_omits_it", async () => {
    let release!: () => void;
    const slow = new Promise<void>((resolve) => (release = resolve));
    const { api } = world({ lists: () => slow.then(() => pageOf([album(1)])) });
    const onsubmit = vi
      .fn<Submit>()
      .mockResolvedValue({ ok: false, message: "No", retry: true });
    mountPicker(api, onsubmit);
    await create();
    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(1);
    });

    release();

    await screen.findByRole("radio", { name: /Holiday/ });
    expect(radios()).toHaveLength(2);
  });
});
