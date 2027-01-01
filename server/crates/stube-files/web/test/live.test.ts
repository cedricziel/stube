import type { CollectionEvent } from "@stube/sdk";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { collectionOf, followSpace } from "../src/live.ts";
import {
  HOME,
  NO_CHANGES,
  SPACES,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  mountItem,
  node,
  nodePath,
  placed,
  placedPath,
  problem,
} from "./fixtures.ts";
import { textOf, write } from "./writing.ts";

const HOME_ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Documents");
const COLLECTION = collectionOf(HOME);
const HOUSEHOLD = "stube:core:household:00000000-0000-7000-8000-000000000002";
const changesPath = (since: string): string =>
  `GET /api/files/v1/spaces/sp_home/changes?since=${since}&max_changes=500`;
/** A `StateChange` moving the home space to `state`. */
const changed = (state: string): CollectionEvent => ({
  kind: "changed",
  changed: { [COLLECTION]: { [HOUSEHOLD]: state } },
});
/** Documents' children: one listing per call, counted in `listed`. */
function children(pages: (call: number) => readonly unknown[]) {
  const counter = {
    listed: 0,
    fixture: () => {
      counter.listed += 1;
      return Response.json({
        items: pages(counter.listed),
        next_cursor: null,
        state: `s${String(counter.listed)}`,
      });
    },
  };
  return counter;
}

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** Opens a window whose event stream the test drives through `emit`. */
function open(route: string, api: Record<string, unknown>, role = "member") {
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route,
    api: { ...SPACES, ...api },
    session: { role },
  });
  const listeners: {
    collections: readonly string[];
    cb: (e: CollectionEvent) => void;
  }[] = [];
  const ctx = {
    ...base,
    events: {
      subscribe: (
        collections: readonly string[],
        cb: (e: CollectionEvent) => void,
      ) => {
        const entry = { collections, cb };
        listeners.push(entry);
        return () => {
          listeners.splice(listeners.indexOf(entry), 1);
        };
      },
    },
  };
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const emit = (event: CollectionEvent): void => {
    for (const l of [...listeners]) l.cb(event);
  };
  return { el, ctx: base, emit, listeners };
}

const names = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("[data-node] .name")].map((e) =>
    e.textContent.trim(),
  );

describe("Files live updates", () => {
  it("shared_upload_without_a_shell_event", async () => {
    vi.useFakeTimers();
    cleanup.push(() => {
      vi.useRealTimers();
    });
    const list = children(() => []);
    let checks = 0;
    const { el } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: list.fixture,
      [placedPath(DOCS.id)]: placed(() => [node(fileId(8), "family.jpg")]),
      [changesPath("s1")]: () =>
        Response.json(
          ++checks < 3 ? NO_CHANGES : { ...NO_CHANGES, created: [fileId(8)] },
        ),
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(checks).toBe(1);
    // The first timer sees no visible change. The next sees the upload.
    await vi.advanceTimersByTimeAsync(10000);
    expect(list.listed).toBe(1);
    await vi.advanceTimersByTimeAsync(10000);
    expect(names(el)).toEqual(["family.jpg"]);
    expect(list.listed).toBe(1);
  });

  it("hidden_or_closed_window_stops_polling", async () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
    cleanup.push(() => {
      hidden.mockRestore();
      vi.useRealTimers();
    });
    const base = filesContext({ api: { [changesPath("s1")]: NO_CHANGES } });
    const following = followSpace(
      base,
      { id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" },
      "s1",
      () => Promise.resolve(true),
      () => Promise.resolve("s1"),
      base.signal,
    );
    await vi.advanceTimersByTimeAsync(0);
    hidden.mockReturnValue(true);
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(30000);
    expect(base.calls.api).toHaveLength(1);
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(base.calls.api).toHaveLength(2);
    following.stop();
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(30000);
    expect(base.calls.api).toHaveLength(2);
  });

  it("temporary_failure_recovers_in_place", async () => {
    vi.useFakeTimers();
    cleanup.push(() => {
      vi.useRealTimers();
    });
    let calls = 0;
    const { el } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [placedPath(DOCS.id)]: (request: Request) =>
        ++calls === 1
          ? problem(503, "urn:stube:problem:unavailable")
          : placed(() => [node(fileId(8), "family.jpg")])(request),
      [changesPath("s1")]: { ...NO_CHANGES, created: [fileId(8)] },
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toBe(1);
    await vi.advanceTimersByTimeAsync(2000);
    expect(names(el)).toEqual(["family.jpg"]);
  });

  it("resumes_local_note_after_revocation", async () => {
    let revoked = false;
    const { el, emit } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [nodePath(DOCS.id)]: () =>
        revoked
          ? problem(404, "urn:stube:problem:not-found", "Folder unavailable")
          : Response.json(DOCS),
    });
    const ui = within(el);
    fireEvent.click(await ui.findByRole("button", { name: "Upload" }));
    fireEvent.click(await ui.findByText("Edit offline note"));
    const note = new File(["# Bridge"], "directions.md");
    fireEvent.change(await ui.findByLabelText("Markdown file"), {
      target: { files: [note] },
    });
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "# Detour");
    fireEvent.click(ui.getByText("Close"));
    revoked = true;
    emit({ kind: "reset" });
    expect(await ui.findByText("Folder unavailable")).toBeTruthy();
    fireEvent.click(await ui.findByRole("button", { name: "Resume note" }));
    expect(textOf(await ui.findByRole("textbox", { name: /^Text of/ }))).toBe(
      "# Detour",
    );
  });

  it("ended_session_replaces_listing_with_sign_in_problem", async () => {
    vi.useFakeTimers();
    cleanup.push(() => {
      vi.useRealTimers();
    });
    let ended = false;
    let reads = 0;
    const { el } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: () => {
        reads += 1;
        return ended
          ? problem(401, "urn:stube:problem:unauthenticated", "Sign in again")
          : Response.json({
              items: [node(fileId(8), "family.jpg")],
              next_cursor: null,
              state: "s1",
            });
      },
      [changesPath("s1")]: () =>
        ended
          ? problem(401, "urn:stube:problem:unauthenticated", "Sign in again")
          : Response.json(NO_CHANGES),
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(names(el)).toEqual(["family.jpg"]);
    expect(reads).toBe(1);
    ended = true;
    await vi.advanceTimersByTimeAsync(10000);
    expect(el.querySelector("[role=alert]")?.textContent).toContain(
      "Sign in again",
    );
    expect(names(el)).toEqual([]);
    expect(reads).toBe(2);
  });

  it("ended_session_keeps_local_note", async () => {
    let ended = false;
    const { el, emit } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [nodePath(DOCS.id)]: () =>
        ended
          ? problem(401, "urn:stube:problem:unauthenticated", "Sign in again")
          : Response.json(DOCS),
      [childrenPath(DOCS.id)]: () =>
        ended
          ? problem(401, "urn:stube:problem:unauthenticated", "Sign in again")
          : Response.json({
              items: [node(fileId(8), "family.jpg")],
              next_cursor: null,
              state: "s1",
            }),
      [changesPath("s1")]: () =>
        ended
          ? problem(401, "urn:stube:problem:unauthenticated", "Sign in again")
          : Response.json(NO_CHANGES),
    });
    const ui = within(el);
    fireEvent.click(await ui.findByRole("button", { name: "Upload" }));
    fireEvent.click(await ui.findByText("Edit offline note"));
    const note = new File(["# Bridge"], "directions.md");
    fireEvent.change(await ui.findByLabelText("Markdown file"), {
      target: { files: [note] },
    });
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "# Detour");
    fireEvent.click(ui.getByText("Close"));
    ended = true;
    emit(changed("s2"));
    expect(await ui.findByText("Sign in again")).toBeTruthy();
    expect(names(el)).toEqual([]);
    fireEvent.click(await ui.findByRole("button", { name: "Resume note" }));
    expect(textOf(await ui.findByRole("textbox", { name: /^Text of/ }))).toBe(
      "# Detour",
    );
  });

  it("revoked_space_rechecks_folder_access", async () => {
    let calls = 0;
    const { el } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: () =>
        ++calls === 1
          ? Response.json({
              items: [node(fileId(8), "family.jpg")],
              next_cursor: null,
              state: "s1",
            })
          : problem(404, "urn:stube:problem:not-found", "No longer available"),
      [changesPath("s1")]: problem(404, "urn:stube:problem:not-found"),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=alert]")?.textContent).toContain(
        "No longer available",
      );
    });
    expect(names(el)).toEqual([]);
  });

  it("remote_upload_appears_without_reload", async () => {
    const rows = [node(fileId(6), "taxes.pdf"), node(fileId(9), "upload.jpg")];
    const list = children(() => rows.slice(0, 1));
    let caughtUp = false;
    const { el, ctx, emit, listeners } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: list.fixture,
      [placedPath(DOCS.id)]: placed(() => rows),
      // Nothing changed while the window subscribed; then the upload lands.
      [changesPath("s1")]: () => {
        const first = !caughtUp;
        caughtUp = true;
        return Response.json(
          first
            ? NO_CHANGES
            : { ...NO_CHANGES, created: [fileId(9)], new_state: "s2" },
        );
      },
    });
    await waitFor(() => {
      expect(names(el)).toEqual(["taxes.pdf"]);
      expect(listeners.map((l) => l.collections)).toEqual([[COLLECTION]]);
      expect(caughtUp).toBe(true);
    });

    emit(changed("s2"));
    await waitFor(() => {
      expect(names(el)).toEqual(["taxes.pdf", "upload.jpg"]);
    });
    expect(el.querySelector("[role=progressbar]")).toBeNull();

    // The state it already holds needs no request.
    emit(changed("s2"));
    await Promise.resolve();
    expect(ctx.calls.api.filter((c) => c.includes("/changes"))).toHaveLength(2);
    expect(list.listed).toBe(1);
  });

  it("changes_that_miss_the_folder_keep_the_listing", async () => {
    const list = children(() => [node(fileId(6), "taxes.pdf")]);
    const { el, ctx } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: list.fixture,
      // A file trashed elsewhere in the space.
      [changesPath("s1")]: { ...NO_CHANGES, destroyed: [fileId(71)] },
    });
    await waitFor(() => {
      expect(names(el)).toEqual(["taxes.pdf"]);
      expect(ctx.calls.api).toContain(changesPath("s1"));
    });
    await Promise.resolve();
    expect(list.listed).toBe(1);
  });

  it("expired_state_lists_again", async () => {
    const list = children((call) =>
      call === 1 ? [] : [node(fileId(9), "upload.jpg")],
    );
    const { el, emit } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [childrenPath(DOCS.id)]: list.fixture,
      [changesPath("s1")]: problem(
        410,
        "urn:stube:problem:cannot-calculate-changes",
      ),
    });
    await waitFor(() => {
      expect(names(el)).toEqual(["upload.jpg"]);
    });
    emit({ kind: "reset" });
    await waitFor(() => {
      expect(list.listed).toBe(3);
    });
  });

  it("live_rename_updates_the_title", async () => {
    let named = 0;
    const { ctx } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [changesPath("s1")]: {
        ...NO_CHANGES,
        updated: [DOCS.id],
        new_state: "s2",
      },
      [nodePath(DOCS.id)]: () => {
        named += 1;
        return Response.json(named === 1 ? DOCS : { ...DOCS, name: "Papers" });
      },
    });
    await waitFor(() => {
      expect(ctx.calls.window).toContainEqual(["setTitle", "Papers"]);
    });
  });

  it("failed_catch_up_is_retried", async () => {
    let calls = 0;
    const base = filesContext({
      api: {
        [changesPath("s1")]: () => {
          calls += 1;
          return calls === 1
            ? problem(503, "urn:stube:problem:unavailable", "Try later")
            : Response.json({
                ...NO_CHANGES,
                created: [fileId(9)],
                new_state: "s2",
              });
        },
      },
    });
    let reloads = 0;
    const following = followSpace(
      base,
      { id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" },
      "s1",
      () => Promise.resolve(false),
      () => {
        reloads += 1;
        return Promise.resolve("s2");
      },
      base.signal,
      () => 0,
    );
    cleanup.push(() => {
      following.stop();
    });
    await waitFor(() => {
      expect(reloads).toBe(1);
    });
    expect(calls).toBe(2);
  });

  it("trashed_folder_shows_the_problem", async () => {
    const { el } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [], [HOME_ROOT]),
      [changesPath("s1")]: { ...NO_CHANGES, destroyed: [DOCS.id] },
      [nodePath(DOCS.id)]: (() => {
        let calls = 0;
        return () => {
          calls += 1;
          return calls === 1
            ? Response.json(DOCS)
            : problem(
                404,
                "urn:stube:problem:not-found",
                "This folder is gone",
              );
        };
      })(),
    });
    await waitFor(() => {
      expect(el.querySelector("[role=alert]")?.textContent).toContain(
        "This folder is gone",
      );
    });
  });
});

const MEDIA = node(folderId(20), "Media", {
  origin: "external",
  available: false,
});
const MOUNT_ID = "stube:files:mount:0190aa00-0000-7000-8000-000000000020";
const MOUNTS = "GET /api/files/v1/mounts";
const mediaApi = (
  state: "unavailable" | "removal_held",
  extra: Record<string, unknown> = {},
) => ({
  ...folder(
    MEDIA,
    [node(fileId(21), "film.mkv", { origin: "external", available: false })],
    [HOME_ROOT],
  ),
  [MOUNTS]: {
    items: [
      mountItem({
        id: MOUNT_ID,
        folder: MEDIA.id,
        state,
        held_removals: state === "removal_held" ? 6000 : null,
        root_changed: state === "unavailable",
        problem: state === "unavailable" ? "replaced" : null,
      }),
    ],
  },
  ...extra,
});

describe("Files mounts", () => {
  it("unavailable_mount_shows_banner", async () => {
    const { el, ctx } = open(`/folder/${MEDIA.id}`, mediaApi("unavailable"));
    await waitFor(() => {
      expect(names(el)).toEqual(["film.mkv"]);
      expect(el.querySelector("[role=status]")?.textContent).toContain(
        "unavailable",
      );
    });
    // Members see no mount administration.
    expect(ctx.calls.api).not.toContain(MOUNTS);
    expect(el.querySelector("[role=status] button")).toBeNull();
  });

  it("admin_accepts_a_changed_root", async () => {
    let body: unknown = null;
    const scan = `POST /api/files/v1/mounts/${MOUNT_ID}/scan`;
    const { el, ctx } = open(
      `/folder/${MEDIA.id}`,
      mediaApi("unavailable", {
        [scan]: async (request: Request) => {
          body = await request.json();
          return new Response(null, { status: 202 });
        },
      }),
      "admin",
    );
    const accept = await waitFor(() => {
      const button = el.querySelector<HTMLButtonElement>(
        "[role=status] button",
      );
      if (!button) throw new Error("no action");
      return button;
    });
    expect(accept.textContent.trim()).toBe("Use the new disk");
    fireEvent.click(accept);
    await waitFor(() => {
      expect(body).toEqual({ accept_new_root: true });
    });
    expect(ctx.calls.toast.at(-1)?.message).toBe("Media is being scanned.");
  });

  it("admin_confirms_held_removals", async () => {
    let body: unknown = null;
    const scan = `POST /api/files/v1/mounts/${MOUNT_ID}/scan`;
    const { el } = open(
      `/folder/${MEDIA.id}`,
      mediaApi("removal_held", {
        [scan]: async (request: Request) => {
          body = await request.json();
          return new Response(null, { status: 202 });
        },
      }),
      "owner",
    );
    const status = await waitFor(() => {
      const found = el.querySelector("[role=status]");
      if (!found?.querySelector("button")) throw new Error("no action");
      return found;
    });
    expect(status.textContent).toContain("6,000");
    const button = status.querySelector("button");
    if (!button) throw new Error("no action");
    fireEvent.click(button);
    await waitFor(() => {
      expect(body).toEqual({ confirm_removals: 6000 });
    });
  });
});
