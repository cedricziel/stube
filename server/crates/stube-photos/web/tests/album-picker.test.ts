import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import type { AlbumSummary, PickerOutcome } from "../src/albums.ts";
import { album } from "./albums-helpers.ts";
import {
  add,
  dialog,
  mountPicker,
  ok,
  radios,
  world,
} from "./album-picker-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

describe("AlbumPicker", () => {
  it("picker_lists_own_albums_and_adds_nothing_until_one_is_chosen", async () => {
    const { api, requests } = world();
    const onsubmit = vi.fn(ok);
    mountPicker(api, onsubmit);

    await screen.findByRole("radio", { name: /Album 1/ });

    expect(requests).toEqual(["GET /api/photos/v1/albums?filter=owned"]);
    expect(
      radios().map((radio) => (radio as HTMLInputElement).checked),
    ).toEqual([false, false]);
    expect((add() as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(add());
    expect(onsubmit).not.toHaveBeenCalled();
  });

  it("picker_submits_the_chosen_album_and_closes_on_success", async () => {
    const { api } = world();
    const onsubmit =
      vi.fn<(chosen: AlbumSummary) => Promise<PickerOutcome>>(ok);
    mountPicker(api, onsubmit);
    await fireEvent.click(
      await screen.findByRole("radio", { name: /Album 2/ }),
    );

    await fireEvent.click(add());

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(onsubmit).toHaveBeenCalledTimes(1);
    expect(onsubmit.mock.calls[0]?.[0].id).toBe(album(2).id);
  });

  it("picker_is_busy_while_submitting_and_refuses_escape_and_cancel", async () => {
    const { api } = world();
    let finish!: (outcome: PickerOutcome) => void;
    const onsubmit = vi.fn(
      () => new Promise<PickerOutcome>((resolve) => (finish = resolve)),
    );
    mountPicker(api, onsubmit);
    await fireEvent.click(
      await screen.findByRole("radio", { name: /Album 1/ }),
    );
    await fireEvent.click(add());

    expect(add().getAttribute("aria-busy")).toBe("true");
    const cancel = within(dialog()).getByRole("button", { name: "Cancel" });
    expect(cancel.getAttribute("aria-disabled")).toBe("true");
    await fireEvent.click(cancel);
    expect(
      screen.queryByRole("dialog", { name: "Add to album" }),
    ).not.toBeNull();
    const escape = new Event("cancel", { cancelable: true });
    dialog().dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true);
    await fireEvent.click(add());
    expect(onsubmit).toHaveBeenCalledTimes(1);

    finish({ ok: true });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
  });

  it("picker_keeps_the_album_and_offers_retry_after_a_failure", async () => {
    const { api } = world();
    const onsubmit = vi
      .fn<(album: AlbumSummary) => Promise<PickerOutcome>>()
      .mockResolvedValueOnce({
        ok: false,
        message: "The photos couldn't be added",
        retry: true,
      })
      .mockResolvedValueOnce({ ok: true });
    mountPicker(api, onsubmit);
    await fireEvent.click(
      await screen.findByRole("radio", { name: /Album 1/ }),
    );
    await fireEvent.click(add());

    expect(
      await within(dialog()).findByText("The photos couldn't be added"),
    ).not.toBeNull();
    expect(
      within(dialog()).getByRole("button", { name: "Retry" }),
    ).not.toBeNull();
    expect((radios()[0] as HTMLInputElement).checked).toBe(true);
    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "Retry" }),
    );

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(onsubmit.mock.calls.map((call) => call[0].id)).toEqual([
      album(1).id,
      album(1).id,
    ]);
  });

  it("picker_reads_the_list_again_when_the_outcome_asks_for_it", async () => {
    const { api, requests } = world();
    const onsubmit = vi.fn(() =>
      Promise.resolve<PickerOutcome>({
        ok: false,
        message: "That album isn't available any more",
        refresh: true,
      }),
    );
    mountPicker(api, onsubmit);
    await fireEvent.click(
      await screen.findByRole("radio", { name: /Album 1/ }),
    );

    await fireEvent.click(add());

    expect(
      await within(dialog()).findByText("That album isn't available any more"),
    ).not.toBeNull();
    await waitFor(() => {
      expect(
        requests.filter((request) => request.startsWith("GET")),
      ).toHaveLength(2);
    });
    const again = await within(dialog()).findAllByRole("radio");
    expect(again.some((radio) => (radio as HTMLInputElement).checked)).toBe(
      false,
    );
  });
});
