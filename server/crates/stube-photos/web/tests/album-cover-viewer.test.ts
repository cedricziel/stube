import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH } from "../src/albums.ts";
import { albumPhotosEn } from "../src/texts/album-photos-en.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { detailOf, json, problem } from "./albums-helpers.ts";
import { held } from "./album-remove-helpers.ts";
import { label } from "./album-cover-helpers.ts";
import {
  COVER_BUTTON,
  coverButton,
  id,
  listCover,
  server,
  settle,
  viewer,
} from "./album-cover-helpers.ts";
import {
  pageStatus,
  recordStatus,
  viewerStatus,
  viewerStatusText,
} from "./status.ts";

beforeAll(polyfillDialog);

const said = (status: { stop: () => string[] }): string[] =>
  status.stop().filter((text) => text !== "");
const FAILED = "The cover couldn't be set. Try again.";

describe("Set as album cover in the viewer", () => {
  it("only_the_owner_is_offered_it", async () => {
    server({ role: "viewer" });
    const view = await viewer(2);
    expect(
      within(view).queryByRole("button", { name: COVER_BUTTON }),
    ).toBeNull();
  });

  it("one_press_sends_the_cover_alone_with_the_revision_and_a_key_and_says_it_once_in_the_viewer", async () => {
    const s = server();
    const view = await viewer(2);
    coverButton(view).focus();
    const page = recordStatus(pageStatus());

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });
    await settle();

    expect(s.patches).toHaveLength(1);
    expect(s.patches[0]?.ifMatch).toBe('"1"');
    expect(s.patches[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(s.patches[0]?.raw).toBe(JSON.stringify({ cover: id(2) }));
    expect(s.state.cover).toBe(id(2));
    expect(said(page)).toEqual([]);
    expect(document.activeElement).toBe(coverButton(view));
  });

  it("the_list_shows_the_new_cover_when_the_member_goes_back", async () => {
    server();
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    await screen.findAllByRole("listitem");

    expect(listCover()).toContain(id(2).slice(id(2).lastIndexOf(":") + 1));
  });

  it("choosing_the_cover_again_is_sent_once_and_said_truthfully_with_the_same_revision", async () => {
    const gate = held();
    const s = server({
      script: (_, count) => (count === 1 ? gate.promise : undefined),
    });
    const view = await viewer(1);
    coverButton(view).focus();
    const heard = recordStatus(viewerStatus());

    // A double click is one request: the second press finds the change pending.
    await fireEvent.click(coverButton(view));
    await fireEvent.click(coverButton(view));
    gate.resolve(s.answer({ cover: id(1) }));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });
    await settle();

    expect(s.patches).toHaveLength(1);
    expect(s.patches[0]?.ifMatch).toBe('"1"');
    expect(s.patches[0]?.raw).toBe(JSON.stringify({ cover: id(1) }));
    // The server stored a no-op: the album did not move on, and nothing says otherwise.
    expect(s.state).toMatchObject({ cover: id(1), revision: 1 });
    expect(said(heard)).toEqual([albumPhotosEn.coverSet]);
    expect(document.activeElement).toBe(coverButton(view));
    expect(coverButton(view).getAttribute("aria-busy")).toBeNull();
  });

  it("pressing_again_while_pending_sends_nothing_and_the_button_says_it_is_busy", async () => {
    const gate = held();
    const s = server({
      script: (_, count) => (count === 1 ? gate.promise : undefined),
    });
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));

    expect(coverButton(view).getAttribute("aria-busy")).toBe("true");
    await fireEvent.click(coverButton(view));
    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );
    await screen.findByRole("dialog", { name: /^Photo from/ });
    await fireEvent.click(coverButton(view));
    await settle();

    expect(s.patches).toHaveLength(1);
    gate.resolve(s.answer({ cover: id(2) }));
  });

  it("closing_and_opening_the_viewer_again_keeps_the_one_pending_change_and_the_one_message", async () => {
    const gate = held();
    const s = server({
      script: (_, count) => (count === 1 ? gate.promise : undefined),
    });
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await fireEvent.keyDown(await screen.findByRole("listbox"), {
      key: "Enter",
    });
    const again = await screen.findByRole("dialog");
    const page = recordStatus(pageStatus());

    expect(coverButton(again).getAttribute("aria-busy")).toBe("true");
    await fireEvent.click(coverButton(again));
    await settle();
    expect(s.patches).toHaveLength(1);
    gate.resolve(s.answer({ cover: id(2) }));
    await settle();

    expect(s.patches).toHaveLength(1);
    expect(said(page)).toEqual([]);
  });

  it("an_answer_after_the_viewer_closed_is_said_once_in_the_page_and_focus_stays_put", async () => {
    const gate = held();
    const s = server({
      script: (_, count) => (count === 1 ? gate.promise : undefined),
    });
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const other = document.createElement("button");
    other.textContent = "elsewhere";
    document.body.append(other);
    other.focus();
    const page = recordStatus(pageStatus());

    gate.resolve(s.answer({ cover: id(2) }));
    await settle();

    expect(said(page)).toEqual([albumPhotosEn.coverSet]);
    expect(document.activeElement).toBe(other);
    other.remove();
  });

  it("a_second_change_carries_the_revision_and_cover_the_first_answered", async () => {
    const s = server();
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });

    // The album is now at revision 2 with photo 2 as its cover: choosing it again is sent too, at
    // that revision, and the server keeps the revision; no stale round trip, no resend.
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(s.patches).toHaveLength(2);
    });
    await settle();
    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );
    await screen.findByRole("dialog", { name: label(3) });
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });

    expect(s.patches.map((sent) => sent.ifMatch)).toEqual([
      '"1"',
      '"2"',
      '"2"',
    ]);
    expect(s.state).toMatchObject({ cover: id(3), revision: 3 });
  });

  it("an_answer_after_leaving_the_album_says_nothing_anywhere", async () => {
    const gate = held();
    const s = server({
      script: (_, count) => (count === 1 ? gate.promise : undefined),
    });
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const page = recordStatus(pageStatus());

    gate.resolve(s.answer({ cover: id(2) }));
    await settle();

    expect(said(page)).toEqual([]);
  });

  it("leaving_the_album_while_pending_says_nothing_anywhere", async () => {
    const gate = held();
    const s = server({
      script: (_, count) => (count === 1 ? gate.promise : undefined),
    });
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const focused = document.activeElement;
    const page = recordStatus(pageStatus());

    gate.resolve(problem("Down", 503));
    await settle();

    expect(said(page)).toEqual([]);
    expect(document.activeElement).toBe(focused);
  });
});

describe("An album whose cover is only the newest photo", () => {
  const backToList = async (view: HTMLElement): Promise<void> => {
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    await screen.findAllByRole("listitem");
  };
  const shown = (n: number): string => id(n).slice(id(n).lastIndexOf(":") + 1);

  it("the_fake_tells_a_chosen_cover_from_the_newest_photo", () => {
    const s = server({ cover: null });
    expect(s.state).toMatchObject({ chosen: null, cover: id(3) });
    s.addNewerPhoto();
    expect(s.state.cover).toBe(id(4));
    s.elsewhere({ cover: id(2) });
    s.addNewerPhoto();
    expect(s.state).toMatchObject({ chosen: id(2), cover: id(2) });
  });

  it("choosing_the_newest_while_it_is_only_the_fallback_is_sent_and_survives_a_newer_photo", async () => {
    const s = server({ cover: null });
    const view = await viewer(3);

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });
    expect(s.patches).toHaveLength(1);
    expect(s.patches[0]?.ifMatch).toBe('"1"');
    expect(s.patches[0]?.raw).toBe(JSON.stringify({ cover: id(3) }));
    expect(s.state.chosen).toBe(id(3));

    s.addNewerPhoto();
    await backToList(view);

    expect(s.state.cover).toBe(id(3));
    expect(listCover()).toContain(shown(3));
    expect(listCover()).not.toContain(shown(4));
  });

  it("without_a_choice_the_cover_moves_to_a_newer_photo", async () => {
    const s = server({ cover: null });
    const view = await viewer(3);
    s.addNewerPhoto();

    await backToList(view);

    expect(s.patches).toHaveLength(0);
    expect(s.state.cover).toBe(id(4));
    expect(listCover()).toContain(shown(4));
  });
});

describe("A cover change that is refused as stale", () => {
  it("an_unrelated_edit_elsewhere_is_a_conflict_nothing_is_resent_and_the_member_chooses_again", async () => {
    const s = server();
    const view = await viewer(2);
    coverButton(view).focus();
    s.elsewhere({ title: "Renamed elsewhere" });
    const viewerSaid = recordStatus(viewerStatus());
    const page = recordStatus(pageStatus());

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverConflict);
    });
    await settle();

    // One PATCH, refused; no second one went out on its own, and the cover is as it was.
    expect(s.patches.map((sent) => sent.ifMatch)).toEqual(['"1"']);
    expect(s.state).toMatchObject({
      cover: id(1),
      title: "Renamed elsewhere",
      revision: 2,
    });
    expect(said(viewerSaid)).toEqual([albumPhotosEn.coverConflict]);
    expect(said(page)).toEqual([]);
    // The header shows the album as the server has it now; focus stayed on the action.
    expect(
      await screen.findByRole("heading", {
        level: 1,
        name: "Renamed elsewhere",
      }),
    ).not.toBeNull();
    expect(document.activeElement).toBe(coverButton(view));
    // The action is available again, and the member's next press goes out at the revision just read.
    expect(coverButton(view).getAttribute("aria-busy")).toBeNull();
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });
    expect(s.patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"2"']);
    expect(s.patches[1]?.raw).toBe(JSON.stringify({ cover: id(2) }));
    expect(s.state).toMatchObject({
      cover: id(2),
      title: "Renamed elsewhere",
      revision: 3,
    });
  });

  it("a_cover_chosen_elsewhere_is_never_overwritten_the_conflict_is_said_once_and_the_member_chooses_again", async () => {
    const s = server();
    const view = await viewer(2);
    coverButton(view).focus();
    s.elsewhere({ cover: id(3) });
    const viewerSaid = recordStatus(viewerStatus());
    const page = recordStatus(pageStatus());

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverConflict);
    });
    await settle();

    expect(s.patches).toHaveLength(1);
    expect(s.state.cover).toBe(id(3));
    expect(said(viewerSaid)).toEqual([albumPhotosEn.coverConflict]);
    expect(said(page)).toEqual([]);
    expect(document.activeElement).toBe(coverButton(view));
    // The newer cover stays; pressing again is the member's own choice, at the revision just read.
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });
    expect(s.patches).toHaveLength(2);
    expect(s.patches[1]?.ifMatch).toBe('"2"');
    expect(s.patches[1]?.raw).toBe(JSON.stringify({ cover: id(2) }));
    expect(s.state.cover).toBe(id(2));
  });

  it("a_cover_chosen_elsewhere_shows_in_the_list_when_the_member_goes_back", async () => {
    const s = server();
    const view = await viewer(2);
    s.elsewhere({ cover: id(3) });
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverConflict);
    });
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    await screen.findAllByRole("listitem");

    expect(listCover()).toContain(id(3).slice(id(3).lastIndexOf(":") + 1));
  });

  it("an_album_that_cannot_be_read_again_still_says_the_conflict_and_sends_nothing_more", async () => {
    const s = server({
      read: (count) => (count >= 2 ? problem("Down", 503) : undefined),
    });
    const view = await viewer(2);
    s.elsewhere({ title: "Moved" });
    const viewerSaid = recordStatus(viewerStatus());

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverConflict);
    });
    await settle();

    expect(said(viewerSaid)).toEqual([albumPhotosEn.coverConflict]);
    expect(coverButton(view).getAttribute("aria-busy")).toBeNull();
    expect(s.patches).toHaveLength(1);
    expect(s.state.cover).toBe(id(1));
  });

  it("an_album_left_while_it_is_read_again_says_nothing_anywhere", async () => {
    const gate = held();
    const s = server({
      read: (count) => (count >= 2 ? gate.promise : undefined),
    });
    const view = await viewer(2);
    s.elsewhere({ title: "Moved" });
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(s.reads()).toBe(2);
    });
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const page = recordStatus(pageStatus());

    gate.resolve(
      json(detailOf(1, { title: "Moved", revision: 2, role: "owner" })),
    );
    await settle();

    expect(said(page)).toEqual([]);
    expect(s.patches).toHaveLength(1);
  });

  it("a_conflict_answered_after_the_album_was_left_says_nothing_anywhere", async () => {
    const gate = held();
    const s = server({ script: () => gate.promise });
    const view = await viewer(2);
    await fireEvent.click(coverButton(view));
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const page = recordStatus(pageStatus());

    gate.resolve(
      problem(
        "Precondition failed",
        412,
        "urn:stube:problem:precondition-failed",
      ),
    );
    await settle();

    expect(said(page)).toEqual([]);
    expect(s.patches).toHaveLength(1);
  });
});

describe("A cover change that fails", () => {
  it("a_failure_with_no_answer_is_said_once_and_the_retry_sends_the_same_key_and_bytes", async () => {
    const s = server({
      script: (_, count) => (count === 1 ? problem("Down", 503) : undefined),
    });
    const view = await viewer(2);

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(FAILED);
    });
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(albumPhotosEn.coverSet);
    });

    expect(s.patches).toHaveLength(2);
    expect(s.patches[1]?.key).toBe(s.patches[0]?.key);
    expect(s.patches[1]?.raw).toBe(s.patches[0]?.raw);
  });

  it("a_photo_the_server_refuses_is_said_and_the_key_is_not_reused", async () => {
    const refusal = () =>
      new Response(
        JSON.stringify({
          type: "urn:stube:problem:validation",
          title: "Validation failed",
          status: 400,
          errors: [
            {
              pointer: "/cover",
              detail: "a cover is a photo this album shows you",
            },
          ],
        }),
        {
          status: 400,
          headers: { "content-type": "application/problem+json" },
        },
      );
    const s = server({
      script: (_, count) => (count <= 2 ? refusal() : undefined),
    });
    const view = await viewer(2);

    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe("That photo can't be the album cover");
    });
    await fireEvent.click(coverButton(view));
    await waitFor(() => {
      expect(s.patches).toHaveLength(2);
    });
    await settle();

    expect(s.patches[1]?.key).not.toBe(s.patches[0]?.key);
    expect(s.state.cover).toBe(id(1));
  });

  it("an_album_that_is_gone_is_said_once", async () => {
    server({
      script: () => problem("Not found", 404, "urn:stube:problem:not-found"),
    });
    const view = await viewer(2);

    await fireEvent.click(coverButton(view));

    await waitFor(() => {
      expect(viewerStatusText()).toBe("This album isn't available any more");
    });
  });
});
