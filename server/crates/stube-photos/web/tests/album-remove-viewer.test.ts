import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH, albumPath, NOT_IN_ALBUM_MESSAGE, REMOVED_MESSAGE } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { album, asset, detailOf, json, open, pageOf, photo, problem } from "./albums-helpers.ts";
import { pageStatus, recordStatus, viewerStatusText } from "./status.ts";

beforeAll(polyfillDialog);

const A = album(1).id;
const UUID = A.slice(A.lastIndexOf(":") + 1);
const REMOVE = `/api/photos/v1/albums/${UUID}/assets/remove`;
const day = (n: number) => photo(n, { taken_local: `2026-07-${String(10 + n)} 10:00:00.0` });
const label = (n: number) => `photo from 2026-07-${String(10 + n)} 10:00:00.0`;
const grid = () => screen.findByRole("listbox", { name: "Photos in this album" });
const dialog = () => screen.queryByRole("dialog");
const settle = async (): Promise<void> => {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((done) => setTimeout(done, 0));
};

interface Sent {
  readonly key: string | null;
  readonly raw: string;
}
interface Held {
  readonly promise: Promise<Response>;
  readonly resolve: (response: Response) => void;
}
const held = (): Held => {
  let resolve: (response: Response) => void = () => undefined;
  const promise = new Promise<Response>((done) => {
    resolve = done;
  });
  return { promise, resolve };
};

/**
 * An album of photos 1..n that takes `POST …/assets/remove` as the server does: a photo that is
 * there is removed, any other is skipped as `not-found`. `answers` scripts the first answers instead.
 */
function server(
  numbers: number[],
  answers: ((sent: Sent) => Response | Promise<Response>)[] = [],
  role = "owner",
  cover: string | null = null,
) {
  const present = [...numbers];
  const sent: Sent[] = [];
  let details = 0;
  const app = open(albumPath(A), {
    detail: () => {
      details += 1;
      return json(detailOf(1, { role, revision: 1 + sent.length, cover }));
    },
    assets: () => pageOf(present.map(day)),
    other: (url, init) => {
      if (url.pathname !== REMOVE || init?.method !== "POST") return undefined;
      const raw = typeof init.body === "string" ? init.body : "";
      const call: Sent = { key: new Headers(init.headers).get("idempotency-key"), raw };
      sent.push(call);
      const scripted = answers[sent.length - 1];
      if (scripted) return scripted(call);
      const wanted = (JSON.parse(raw) as { assets: string[] }).assets;
      const removed = wanted.filter((id) => present.some((n) => asset(n) === id));
      for (const id of removed)
        present.splice(
          present.findIndex((n) => asset(n) === id),
          1,
        );
      return json({
        removed,
        skipped: wanted
          .filter((id) => !removed.includes(id))
          .map((id) => ({ id, reason: "not-found" })),
      });
    },
  });
  return { app, sent, present, details: () => details };
}

/** Opens the viewer on photo `n` (1-based position) and returns it. */
async function viewer(position: number, name: string) {
  const list = await grid();
  for (let step = 1; step < position; step += 1)
    await fireEvent.keyDown(list, { key: "ArrowRight" });
  await fireEvent.keyDown(list, { key: "Enter" });
  return screen.findByRole("dialog", { name });
}
const removeButton = (view: HTMLElement) =>
  within(view).getByRole("button", { name: "Remove from album" });

describe("Removing a photo from an album in the viewer", () => {
  it("removes_the_photo_and_the_viewer_moves_to_its_neighbour", async () => {
    const s = server([1, 2, 3]);
    const view = await viewer(2, label(2));

    await fireEvent.click(removeButton(view));

    await screen.findByRole("dialog", { name: label(3) });
    expect(s.sent).toHaveLength(1);
    expect(JSON.parse(s.sent[0]?.raw ?? "{}")).toEqual({ assets: [asset(2)] });
    expect(s.sent[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(viewerStatusText()).toBe(REMOVED_MESSAGE);
    // The viewer says it inside the dialog; the page says nothing while the viewer is on screen.
    expect(pageStatus().textContent).toBe("");
    // No confirmation was asked for, and nothing but membership changed.
    expect(screen.queryByRole("dialog", { name: /remove/i })).toBeNull();
  });

  it("the_last_neighbour_before_it_takes_over_when_there_is_none_after", async () => {
    server([1, 2]);
    const view = await viewer(2, label(2));

    await fireEvent.click(removeButton(view));

    await screen.findByRole("dialog", { name: label(1) });
    expect(screen.getAllByRole("option")).toHaveLength(1);
  });

  it("removing_the_only_photo_closes_the_viewer_puts_focus_on_the_title_and_says_so_once", async () => {
    server([1]);
    const view = await viewer(1, label(1));
    const status = recordStatus(pageStatus());

    await fireEvent.click(removeButton(view));

    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    await settle();
    expect(screen.getByText("No photos in this album yet")).not.toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
    expect(status.stop().filter((text) => text !== "")).toEqual([REMOVED_MESSAGE]);
  });

  it("closing_the_viewer_after_a_removal_puts_focus_on_the_neighbour_tile", async () => {
    server([1, 2, 3]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await screen.findByRole("dialog", { name: label(3) });

    await fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }),
    );

    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    expect(document.activeElement).toBe(
      screen.getByRole("listbox", { name: "Photos in this album" }),
    );
    expect(screen.getByRole("listbox").getAttribute("aria-activedescendant")).toBe(
      screen.getAllByRole("option")[1]?.id,
    );
  });

  it("reads_the_album_and_the_listing_again_after_the_removal", async () => {
    const s = server([1, 2, 3]);
    const view = await viewer(1, label(1));
    const before = s.app.photoRequests().length;
    const reads = s.details();

    await fireEvent.click(removeButton(view));

    await waitFor(() => {
      expect(s.details()).toBe(reads + 1);
      expect(s.app.photoRequests().length).toBe(before + 1);
    });
  });

  it("a_photo_the_server_did_not_find_leaves_the_grid_and_is_said_so_accurately", async () => {
    const s = server(
      [1, 2, 3],
      [() => json({ removed: [], skipped: [{ id: asset(2), reason: "not-found" }] })],
    );
    const view = await viewer(2, label(2));

    await fireEvent.click(removeButton(view));

    await screen.findByRole("dialog", { name: label(3) });
    expect(viewerStatusText()).toBe(NOT_IN_ALBUM_MESSAGE);
    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(s.sent).toHaveLength(1);
  });

  it("is_not_offered_to_anyone_but_the_owner", async () => {
    server([1, 2], [], "member");
    const view = await viewer(1, label(1));

    expect(within(view).queryByRole("button", { name: "Remove from album" })).toBeNull();
  });

  it("a_failed_removal_keeps_the_photo_and_a_retry_sends_the_same_key_and_bytes", async () => {
    const s = server([1, 2, 3], [() => problem("Down", 503)]);
    const view = await viewer(2, label(2));

    await fireEvent.click(removeButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe("The photo couldn't be removed from the album");
    });
    expect(screen.getAllByRole("option")).toHaveLength(3);
    expect(screen.getByRole("dialog", { name: label(2) })).toBe(view);

    await fireEvent.click(removeButton(view));
    await screen.findByRole("dialog", { name: label(3) });

    expect(s.sent).toHaveLength(2);
    expect(s.sent[1]).toEqual(s.sent[0]);
  });

  it("a_refused_removal_ends_its_key_so_the_next_try_is_a_new_request", async () => {
    const s = server([1, 2, 3], [() => problem("No", 400, "urn:stube:problem:validation")]);
    const view = await viewer(2, label(2));

    await fireEvent.click(removeButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe("The photo couldn't be removed from the album");
    });
    await fireEvent.click(removeButton(view));
    await screen.findByRole("dialog", { name: label(3) });

    expect(s.sent).toHaveLength(2);
    expect(s.sent[1]?.raw).toBe(s.sent[0]?.raw);
    expect(s.sent[1]?.key).not.toBe(s.sent[0]?.key);
  });

  it("an_album_that_is_gone_says_so_and_keeps_the_photos", async () => {
    server([1, 2], [() => problem("Not found", 404, "urn:stube:problem:not-found")]);
    const view = await viewer(1, label(1));

    await fireEvent.click(removeButton(view));

    await waitFor(() => {
      expect(viewerStatusText()).toBe("This album isn't available any more");
    });
    expect(screen.getAllByRole("option")).toHaveLength(2);
  });

  it("one_request_at_a_time_while_the_answer_is_awaited", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));

    await fireEvent.click(removeButton(view));
    await fireEvent.click(removeButton(view));
    await settle();

    expect(s.sent).toHaveLength(1);
    expect(removeButton(view).getAttribute("aria-busy")).toBe("true");
    gate.resolve(json({ removed: [asset(2)], skipped: [] }));
    await screen.findByRole("dialog", { name: label(3) });
  });

  it("an_answer_after_the_viewer_closed_still_drops_the_photo_and_says_so_without_stealing_focus", async () => {
    const gate = held();
    server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    const status = recordStatus(pageStatus());

    gate.resolve(json({ removed: [asset(2)], skipped: [] }));

    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(2);
    });
    await settle();
    expect(document.activeElement).toBe(
      screen.getByRole("listbox", { name: "Photos in this album" }),
    );
    expect(status.stop().filter((text) => text !== "")).toEqual([REMOVED_MESSAGE]);
  });

  it("an_answer_after_the_member_left_the_album_changes_nothing_and_steals_no_focus", async () => {
    const gate = held();
    const s = server([1, 2], [() => gate.promise]);
    const view = await viewer(1, label(1));
    await fireEvent.click(removeButton(view));
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const focused = document.activeElement;
    const status = recordStatus(pageStatus());
    const reads = s.details();

    gate.resolve(json({ removed: [asset(1)], skipped: [] }));
    await settle();

    expect(document.activeElement).toBe(focused);
    expect(status.stop().filter((text) => text !== "")).toEqual([]);
    expect(s.details()).toBe(reads);
  });
});

describe("The albums list after a removal", () => {
  it("shows_the_cover_the_album_has_now_and_leaves_the_count_alone", async () => {
    let cleared = false;
    const app = open(ALBUMS_PATH, {
      albums: () => pageOf([album(1, { cover: asset(1), count: 3 })]),
      detail: () =>
        json(detailOf(1, { cover: cleared ? asset(2) : asset(1), revision: cleared ? 2 : 1 })),
      assets: () => pageOf([day(1), day(2)].filter((p) => !cleared || p.id !== asset(1))),
      other: (url, init) => {
        if (url.pathname !== REMOVE || init?.method !== "POST") return undefined;
        cleared = true;
        return json({ removed: [asset(1)], skipped: [] });
      },
    });
    const tile = (await screen.findByText("Album 1")).closest("li") as HTMLElement;
    expect(tile.querySelector("img")?.getAttribute("src")).toContain(asset(1).slice(-12));
    app.ctx.navigate(albumPath(A));
    const view = await viewer(1, label(1));

    await fireEvent.click(removeButton(view));
    await screen.findByRole("dialog", { name: label(2) });
    await settle();
    app.ctx.navigate(ALBUMS_PATH);

    await screen.findByRole("heading", { level: 1, name: "Albums" });
    const back = (await screen.findByText("Album 1")).closest("li") as HTMLElement;
    expect(back.querySelector("img")?.getAttribute("src")).toContain(asset(2).slice(-12));
    expect(within(back).getByText("3 items")).not.toBeNull();
  });
});
