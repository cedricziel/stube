import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus } from "./status.ts";

beforeAll(polyfillDialog);

const A = album(1).id;
const UUID_A = A.slice(A.lastIndexOf(":") + 1);

/** What one PATCH carried, as sent. */
interface Sent {
  readonly ifMatch: string | null;
  readonly key: string | null;
  readonly raw: string;
}

/**
 * A server with one album: `GET` answers what it holds, `PATCH` holds `If-Match` against its
 * revision. `fail` answers a PATCH instead of the server, `count` being the number of PATCHes so far.
 */
function album1(
  fail?: (count: number) => Response | Promise<Response> | undefined,
) {
  const state = { title: "Album 1", description: "By the sea", revision: 1 };
  const patches: Sent[] = [];
  const read = () =>
    detailOf(1, { ...state, updated_at: "2026-07-12T11:00:00Z" });
  const options = {
    albums: () => pageOf([album(2), album(1)]),
    detail: () => json(read()),
    other: (url: URL, init?: RequestInit) => {
      if (init?.method !== "PATCH" || !url.pathname.endsWith(UUID_A))
        return undefined;
      const headers = new Headers(init.headers);
      const sent = {
        ifMatch: headers.get("if-match"),
        key: headers.get("idempotency-key"),
        raw: typeof init.body === "string" ? init.body : "",
      };
      patches.push(sent);
      const failed = fail?.(patches.length);
      if (failed) return failed;
      if (sent.ifMatch !== `"${String(state.revision)}"`)
        return problem(
          "Precondition failed",
          412,
          "urn:stube:problem:precondition-failed",
        );
      Object.assign(state, JSON.parse(sent.raw) as object);
      state.revision += 1;
      return json(read());
    },
  };
  return { state, patches, options };
}

const heading = (name: string) =>
  screen.findByRole("heading", { level: 1, name });
const editButton = () => screen.getByRole("button", { name: "Edit album" });
async function openEdit() {
  editButton().focus();
  await fireEvent.click(editButton());
  return screen.findByRole("dialog", { name: "Edit album" });
}
const field = (dialog: HTMLElement, name: string) =>
  within(dialog).getByRole("textbox", { name }) as HTMLInputElement;
const type = (dialog: HTMLElement, name: string, value: string) =>
  fireEvent.input(field(dialog, name), { target: { value } });
const save = (dialog: HTMLElement) =>
  fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
const alert = (dialog: HTMLElement) =>
  waitFor(() => {
    const text = within(dialog).getByRole("alert").textContent;
    expect(text).not.toBe("");
    return text;
  });

describe("Edit album", () => {
  it("edit_opens_with_the_albums_words_and_saves_with_if_match_and_a_key", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");

    const dialog = await openEdit();

    expect(field(dialog, "Title").value).toBe("Album 1");
    expect(field(dialog, "Description").value).toBe("By the sea");
    await type(dialog, "Title", "  Alps  ");
    await save(dialog);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });

    expect(server.patches).toHaveLength(1);
    expect(server.patches[0]?.ifMatch).toBe('"1"');
    expect(server.patches[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    // Only what changed goes out, the title trimmed.
    expect(server.patches[0]?.raw).toBe('{"title":"Alps"}');
    expect(await heading("Alps")).not.toBeNull();
    expect(pageStatus().textContent).toBe("Album saved");
    expect(document.activeElement).toBe(editButton());
  });

  it("saved_album_moves_to_the_top_of_the_list_under_its_new_title", async () => {
    const server = album1();
    open("/albums", server.options);
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    await heading("Alps");

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );

    const tiles = await screen.findAllByRole("listitem");
    expect(tiles[0]?.textContent).toContain("Alps");
    expect(tiles[1]?.textContent).toContain("Album 2");
  });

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
    await fireEvent.click(editButton());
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
      expect(within(dialog).getByRole("alert").textContent).toContain("couldn't be reloaded");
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

  it("blank_title_is_refused_before_any_request", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "   ");

    await save(dialog);

    expect(await within(dialog).findByText("Enter a title")).not.toBeNull();
    expect(server.patches).toHaveLength(0);
    expect(document.activeElement).toBe(field(dialog, "Title"));
  });

  it("saving_what_the_album_already_says_closes_without_a_request", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", " Album 1 ");

    await save(dialog);

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });
    expect(server.patches).toHaveLength(0);
  });

  it("enter_in_a_field_saves", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");

    const form = dialog.querySelector("form");
    if (!form) throw new Error("no form");
    await fireEvent.submit(form);

    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
  });

  it("an_album_that_is_not_the_members_has_no_edit_button", async () => {
    open(albumPath(A), { detail: () => json(detailOf(1, { role: "viewer" })) });
    await heading("Album 1");

    expect(screen.queryByRole("button", { name: "Edit album" })).toBeNull();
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
});
