import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { grid, label, settle } from "./album-remove-helpers.ts";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  pageOf,
  photo,
  type Options,
} from "./albums-helpers.ts";
import { picked, tile } from "./album-remove-selection-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(polyfillDialog);

const ME = "stube:core:account:00000000-0000-7000-8000-000000000001";
const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const day = (n: number, by: string) =>
  photo(n, {
    taken_local: `2026-07-${String(10 + n)} 10:00:00.0`,
    added_by: by,
  });

interface World {
  readonly role?: string;
  /** Who added photos 1, 2 and 3. */
  readonly by?: readonly string[];
  readonly skipped?: readonly {
    readonly id: string;
    readonly reason: string;
  }[];
  readonly session?: Options["session"];
  readonly hub?: boolean;
}

/** An album of three photos: the first and third the caller's, the second Sam's. */
function server(world: World = {}) {
  const adds: unknown[] = [];
  const downloads: unknown[] = [];
  const by = world.by ?? [ME, SAM, ME];
  const app = open(albumPath(album(2).id), {
    ...(world.session ? { session: world.session } : {}),
    ...(world.hub ? { hub: true } : {}),
    albums: () => pageOf([album(1)]),
    detail: () =>
      json(
        detailOf(2, {
          title: "Lake",
          role: world.role ?? "contributor",
          owner: SAM,
        }),
      ),
    assets: () => pageOf(by.map((adder, at) => day(at + 1, adder))),
    other: (url, init) => {
      if (init?.method !== "POST") return undefined;
      const body = JSON.parse(init.body as string) as { assets: string[] };
      if (url.pathname === "/api/photos/v1/downloads") {
        downloads.push(body);
        return json({
          download: "/api/photos/v1/downloads/t",
          name: "a.zip",
          items: 2,
          bytes: 9,
        });
      }
      if (url.pathname.endsWith("/assets")) {
        adds.push(body);
        const skipped = world.skipped ?? [];
        const added = body.assets.filter(
          (id) => !skipped.some((one) => one.id === id),
        );
        return json({ added, skipped });
      }
      return undefined;
    },
  });
  return { ...app, adds, downloads };
}

const bar = () => screen.getByRole("toolbar", { name: "Selection" });
const action = (name: string) =>
  within(bar()).getByRole<HTMLButtonElement>("button", { name });
const selected = () =>
  screen
    .getAllByRole("option")
    .filter((one) => one.getAttribute("aria-selected") === "true");
const reason = () =>
  document.querySelector("[data-selection-reason]")?.textContent.trim() ?? "";

async function addTo(name: RegExp): Promise<void> {
  await fireEvent.click(action("Add to album"));
  const picker = await screen.findByRole(
    "dialog",
    { name: "Add to album" },
    { timeout: 5000 },
  );
  await fireEvent.click(await within(picker).findByRole("radio", { name }));
  await fireEvent.click(within(picker).getByRole("button", { name: "Add" }));
}

describe("Picked photos of an album", () => {
  it("adds_my_own_photos_to_another_album_and_leaves_select_mode", async () => {
    const s = server();
    await picked(1, 3);
    const status = recordStatus(pageStatus());

    await addTo(/Album 1/);

    await waitFor(() => {
      expect(screen.queryByRole("toolbar", { name: "Selection" })).toBeNull();
    });
    await settle();
    expect(s.adds).toEqual([{ assets: [asset(1), asset(3)] }]);
    expect(s.ctx.calls.toast.map((toast) => toast.message)).toEqual([
      "Added 2 photos.",
    ]);
    expect(status.stop()).not.toContain("Added 2 photos.");
  });

  it("keeps_the_photos_that_could_not_be_added_picked", async () => {
    server({
      by: [ME, ME, ME],
      skipped: [
        { id: asset(2), reason: "forbidden" },
        { id: asset(3), reason: "not-found" },
      ],
    });
    await picked(1, 2, 3);
    const status = recordStatus(pageStatus());

    await addTo(/Album 1/);

    await waitFor(() => {
      expect(selected()).toHaveLength(2);
    });
    await settle();
    expect(selected()).toEqual([tile(2), tile(3)]);
    const note = document.querySelector("[data-selection-note]");
    expect(note?.getAttribute("aria-hidden")).toBe("true");
    expect(note?.textContent).toBe(
      "Added 1 photo. 2 photos couldn't be added.",
    );
    expect(status.stop()).toContain(
      "Added 1 photo. 2 photos couldn't be added.",
    );
  });

  it("disables_adding_and_removing_for_someone_elses_photo_and_says_why", async () => {
    server();
    await picked(1);
    expect(action("Add to album").disabled).toBe(false);
    expect(action("Remove from album").disabled).toBe(false);
    expect(reason()).toBe("");

    await fireEvent.click(tile(2));

    expect(selected()).toHaveLength(2);
    expect(action("Add to album").disabled).toBe(true);
    expect(action("Remove from album").disabled).toBe(true);
    expect(
      await within(bar()).findByRole("button", { name: "Download" }),
    ).not.toBeNull();
    expect(reason()).toBe("You can add or remove only your own photos.");
    expect(
      action("Add to album").getAttribute("aria-describedby"),
    ).toBeTruthy();
  });

  it("lets_the_owner_remove_but_not_add_a_contributors_photo", async () => {
    server({ role: "owner", by: [SAM, SAM, SAM] });
    await picked(1);

    expect(action("Remove from album").disabled).toBe(false);
    expect(action("Add to album").disabled).toBe(true);
    expect(reason()).toBe("You can add only your own photos.");
  });

  it("offers_download_to_someone_who_may_only_look", async () => {
    server({ role: "viewer", by: [SAM, SAM, SAM] });
    await picked(1, 2);

    expect(action("Remove from album").disabled).toBe(true);
    expect(action("Add to album").disabled).toBe(true);
    expect(
      await within(bar()).findByRole("button", { name: "Download" }),
    ).not.toBeNull();
  });

  it("downloads_the_choice_by_id_and_keeps_it", async () => {
    const s = server();
    await picked(1, 2);

    await fireEvent.click(
      await within(bar()).findByRole("button", { name: "Download" }),
    );

    await waitFor(() => {
      expect(s.downloads).toEqual([{ assets: [asset(1), asset(2)] }]);
    });
    expect(selected()).toHaveLength(2);
  });

  it("extends_over_every_photo_with_shift", async () => {
    server();
    const list = await grid();
    await fireEvent.click(screen.getByRole("button", { name: "Select" }));
    list.focus();
    await fireEvent.keyDown(list, { key: " " });
    await fireEvent.keyDown(list, { key: "End", shiftKey: true });

    expect(selected()).toHaveLength(3);
  });

  it("names_the_two_downloads_apart", async () => {
    server();
    await picked(1);

    expect(
      await screen.findByRole("button", { name: "Download album" }),
    ).not.toBeNull();
    expect(
      await within(bar()).findByRole("button", { name: "Download" }),
    ).not.toBeNull();
    expect(screen.getAllByRole("button", { name: "Download" })).toHaveLength(1);
  });

  it("offers_no_download_where_the_host_saves_files_itself", async () => {
    server({ hub: true });
    await picked(1);

    expect(action("Add to album")).not.toBeNull();
    expect(
      within(bar()).queryByRole("button", { name: "Download" }),
    ).toBeNull();
  });

  it("gives_a_link_visitor_nothing_new", async () => {
    server({
      session: { kind: "link", role: "guest" },
      role: "viewer",
      by: [SAM, SAM, SAM],
    });
    await settle();

    expect(screen.queryByRole("button", { name: "Select" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Add to album" })).toBeNull();
    expect(label(1)).toBeTruthy();
  });
});
