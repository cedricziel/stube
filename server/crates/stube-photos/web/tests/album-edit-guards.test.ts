import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { detailOf, json, open, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus } from "./status.ts";
import {
  A,
  album1,
  alert,
  field,
  heading,
  openEdit,
  save,
  type,
} from "./album-edit-helpers.ts";
import { chooseAction } from "./album-action-helpers.ts";

beforeAll(polyfillDialog);

describe("Edit album guards", () => {
  it("every_save_carries_the_revision_it_was_made_against", async () => {
    const server = album1((count) =>
      count === 1 ? problem("Down", 503) : undefined,
    );
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    await alert(dialog);
    await save(dialog);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });
    await chooseAction("Edit album");
    const again = await screen.findByRole("dialog", { name: "Edit album" });
    await type(again, "Title", "Coast");
    await save(again);
    await waitFor(() => {
      expect(server.patches).toHaveLength(3);
    });

    expect(server.patches.map((sent) => sent.ifMatch)).toEqual([
      '"1"',
      '"1"',
      '"2"',
    ]);
  });

  it.each([
    ["a 5xx", () => problem("Down", 503)],
    ["no answer", () => Promise.reject(new TypeError("offline"))],
    [
      "a 429",
      () => problem("Slow down", 429, "urn:stube:problem:rate-limited"),
    ],
    [
      "a request still running",
      () => problem("Conflict", 409, "urn:stube:problem:conflict"),
    ],
  ])("retry_after_%s_reuses_the_key_and_the_bytes", async (_, answer) => {
    const server = album1((count) => (count === 1 ? answer() : undefined));
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await type(dialog, "Description", "Snow");
    await save(dialog);
    expect(await alert(dialog)).toContain("couldn't be saved");

    await save(dialog);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });

    expect(server.patches).toHaveLength(2);
    expect(server.patches[1]?.key).toBe(server.patches[0]?.key);
    expect(server.patches[1]?.raw).toBe(server.patches[0]?.raw);
    expect(server.patches[0]?.raw).toBe(
      '{"title":"Alps","description":"Snow"}',
    );
  });

  it("a_new_edit_after_a_refusal_gets_a_new_key", async () => {
    const server = album1((count) =>
      count === 1
        ? new Response(
            JSON.stringify({
              type: "urn:stube:problem:validation",
              title: "Validation failed",
              status: 400,
              errors: [
                { pointer: "/title", detail: "a title is 1 to 200 characters" },
              ],
            }),
            {
              status: 400,
              headers: { "content-type": "application/problem+json" },
            },
          )
        : undefined,
    );
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    await waitFor(() => {
      expect(
        within(dialog).getByText("a title is 1 to 200 characters"),
      ).not.toBeNull();
    });

    await type(dialog, "Title", "Alps again");
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(2);
    });

    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
  });

  it("stale_save_keeps_the_draft_rereads_the_album_and_the_next_save_wins", async () => {
    const server = album1();
    const app = open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "My title");
    await type(dialog, "Description", "My words");
    // A real add moves the revision while the dialog is open.
    server.state.revision = 2;
    server.state.title = "Renamed elsewhere";
    await save(dialog);

    expect(await alert(dialog)).toBe(
      "This album changed. Review and save again.",
    );

    expect(field(dialog, "Title").value).toBe("My title");
    expect(field(dialog, "Description").value).toBe("My words");
    expect(screen.getByRole("dialog", { name: "Edit album" })).toBe(dialog);
    await waitFor(() => {
      expect(app.detailRequests()).toHaveLength(2);
    });
    // The header shows what is there now, behind the dialog.
    expect(await heading("Renamed elsewhere")).not.toBeNull();
    await save(dialog);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });

    expect(server.patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"2"']);
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    expect(server.state).toMatchObject({
      title: "My title",
      description: "My words",
      revision: 3,
    });
    expect(await heading("My title")).not.toBeNull();
  });

  it("stale_save_whose_reread_fails_says_so_and_keeps_the_draft", async () => {
    const server = album1();
    let reads = 0;
    const open1 = open(albumPath(A), {
      ...server.options,
      detail: () => {
        reads += 1;
        return reads === 1
          ? json(detailOf(1, server.state))
          : problem("Down", 503);
      },
    });
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "My title");
    server.state.revision = 2;
    await save(dialog);

    await waitFor(() => {
      expect(within(dialog).getByRole("alert").textContent).toContain(
        "couldn't be reloaded",
      );
    });

    expect(field(dialog, "Title").value).toBe("My title");
    expect(open1.detailRequests()).toHaveLength(2);
  });

  it("a_gone_album_says_so_and_offers_no_retry", async () => {
    const server = album1(() =>
      problem("Not found", 404, "urn:stube:problem:not-found"),
    );
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");

    await save(dialog);

    expect(await alert(dialog)).toBe("That album isn't available any more");
    expect(field(dialog, "Title").value).toBe("Alps");
  });

  it("late_answer_after_leaving_updates_the_list_and_says_nothing", async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const server = album1();
    const patch = server.options.other;
    const open1 = open("/albums", {
      ...server.options,
      other: (url, init) => {
        const answer = patch(url, init);
        return answer && init?.method === "PATCH"
          ? held.then(() => answer)
          : answer;
      },
    });
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    const heading1 = await screen.findByRole("heading", {
      level: 1,
      name: "Albums",
    });
    const before = pageStatus().textContent;
    const focused = document.activeElement;

    release();

    await waitFor(() => {
      expect(screen.getAllByRole("listitem")[0]?.textContent).toContain("Alps");
    });
    expect(pageStatus().textContent).toBe(before);
    expect(document.activeElement).toBe(focused);
    expect(heading1.textContent).toBe("Albums");
    expect(open1.albumRequests()).toHaveLength(1);
  });

  it("a_terminal_refusal_ends_the_key_so_the_same_draft_goes_out_under_a_new_one", async () => {
    const server = album1((count) =>
      count === 1 ? problem("Rejected", 400) : undefined,
    );
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    expect(await alert(dialog)).toBe("Rejected");

    // The identical draft, against the same revision.
    await save(dialog);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });

    expect(server.patches).toHaveLength(2);
    expect(server.patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"1"']);
    expect(server.patches[0]?.raw).toBe('{"title":"Alps"}');
    expect(server.patches[1]?.raw).toBe(server.patches[0]?.raw);
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
  });

  it("a_late_refusal_as_stale_after_leaving_reads_nothing_and_says_nothing", async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const server = album1();
    const patch = server.options.other;
    const app = open("/albums", {
      ...server.options,
      other: (url, init) => {
        const answer = patch(url, init);
        return answer && init?.method === "PATCH"
          ? held.then(() => answer)
          : answer;
      },
    });
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    // The album moved on, so the answer to the held save is a 412.
    server.state.revision = 2;
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    const reads = app.detailRequests().length;
    const status = pageStatus().textContent;
    const focused = document.activeElement;

    release();
    await new Promise((resolve) => setTimeout(resolve, 100));

    expect(app.detailRequests()).toHaveLength(reads);
    expect(screen.queryByText(/This album changed/)).toBeNull();
    expect(pageStatus().textContent).toBe(status);
    expect(document.activeElement).toBe(focused);
    expect(server.patches).toHaveLength(1);
  });

  it("while_a_save_is_pending_a_second_submit_goes_nowhere_and_cancel_is_refused", async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const server = album1();
    const patch = server.options.other;
    open(albumPath(A), {
      ...server.options,
      other: (url, init) => {
        const answer = patch(url, init);
        return answer && init?.method === "PATCH"
          ? held.then(() => answer)
          : answer;
      },
    });
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });

    // A second click, and Enter again (the form's own submit).
    await save(dialog);
    const form = dialog.querySelector("form");
    if (!form) throw new Error("expected the form");
    await fireEvent.submit(form);
    // A disabled button takes no click in a browser; the real-Chromium test presses it.
    const cancel = within(dialog).getByRole<HTMLButtonElement>("button", {
      name: "Cancel",
    });

    expect(server.patches).toHaveLength(1);
    expect(cancel.disabled).toBe(true);
    expect(screen.getByRole("dialog", { name: "Edit album" })).toBe(dialog);
    release();
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });
    expect(server.patches).toHaveLength(1);
    expect(server.state.title).toBe("Alps");
  });
});
