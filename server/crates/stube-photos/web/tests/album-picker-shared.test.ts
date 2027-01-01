import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import {
  add,
  dialog,
  mountPicker,
  ok,
  radios,
  world,
} from "./album-picker-helpers.ts";
import { album, detailOf, json, pageOf, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const ROBIN = "stube:core:account:0190aa00-0000-7000-8000-0000000000a2";
const lake = album(5, {
  title: "Lake",
  count: 3,
  role: "contributor",
  owner: SAM,
  shared: true,
});
const garden = album(6, {
  title: "Garden",
  role: "viewer",
  owner: SAM,
  shared: true,
});
const party = album(7, {
  title: "Party",
  role: "contributor",
  owner: SAM,
  shared: true,
});
const members = () =>
  json({
    items: [
      { id: SAM, display_name: "Sam", role: "owner" },
      { id: ROBIN, display_name: "Robin", role: "member" },
    ],
    next_cursor: null,
  });
const detail = () =>
  json(
    detailOf(5, {
      role: "contributor",
      owner: SAM,
      audience: { everyone: false, accounts: [SAM, ROBIN] },
    }),
  );

describe("AlbumPicker with albums others share", () => {
  it("picker_lists_albums_one_may_add_to", async () => {
    // The second page is read too: an album further down would otherwise be missing.
    const { api } = world({
      shared: (url) =>
        url.searchParams.has("cursor")
          ? pageOf([party])
          : pageOf([lake, garden], "next"),
      members,
      detail,
    });
    const onsubmit = vi.fn(ok);
    mountPicker(api, onsubmit);

    const group = await within(dialog()).findByRole("group", {
      name: "Shared with me",
    });
    expect(within(group).getAllByRole("radio")).toHaveLength(2);
    expect(within(group).getByRole("radio", { name: /Lake/ })).not.toBeNull();
    expect(within(group).getByText("Shared by Sam · 3 items")).not.toBeNull();
    expect(within(group).queryByRole("radio", { name: /Garden/ })).toBeNull();
    expect(radios()).toHaveLength(4);
  });

  it("who_sees_the_photos_is_said_before_anything_is_added", async () => {
    let answer!: (response: Response) => void;
    const { api } = world({
      shared: () => pageOf([lake]),
      members,
      detail: () => new Promise((resolve) => (answer = resolve)),
    });
    const onsubmit = vi.fn(ok);
    mountPicker(api, onsubmit);

    await fireEvent.click(await screen.findByRole("radio", { name: /Lake/ }));
    expect((add() as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.submit(screen.getByRole("radio", { name: /Lake/ }));
    expect(onsubmit).not.toHaveBeenCalled();
    answer(detail());

    expect(
      await screen.findByText(/^Sam and Robin can see what you add\./),
    ).not.toBeNull();
    await fireEvent.click(add());
    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(1);
    });
  });

  it("an_album_of_one_s_own_says_nothing_of_others", async () => {
    const { api } = world({ shared: () => pageOf([lake]), members, detail });
    mountPicker(api, ok);
    await screen.findByRole("radio", { name: /Lake/ });

    await fireEvent.click(screen.getByRole("radio", { name: /Album 1/ }));

    expect((add() as HTMLButtonElement).disabled).toBe(false);
    expect(screen.queryByText(/can see what you add/)).toBeNull();
  });

  it("without_an_album_to_add_to_the_picker_is_as_it_was", async () => {
    const { api, requests, sharedReads } = world({
      shared: () => pageOf([garden]),
      members,
    });
    mountPicker(api, ok);
    await screen.findByRole("radio", { name: /Album 1/ });

    await waitFor(() => {
      expect(sharedReads).toEqual(["GET /api/photos/v1/albums?filter=shared"]);
    });
    expect(screen.queryByRole("group", { name: "Shared with me" })).toBeNull();
    expect(requests.some((request) => request.includes("household"))).toBe(
      false,
    );
  });

  it("shared_albums_that_cannot_be_read_leave_the_own_ones", async () => {
    const { api } = world({ shared: () => problem("Down", 503) });
    mountPicker(api, ok);

    expect(
      await screen.findByText("Shared albums could not be loaded."),
    ).not.toBeNull();
    expect(radios()).toHaveLength(2);
  });
});
