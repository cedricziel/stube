import { describe, expect, it, vi } from "vitest";
import { UploadQueue } from "../src/upload-queue.ts";
import { folder, ROOT } from "./upload-fake.ts";
import { fakeServer, HASH } from "./upload-server.ts";

const ALBUM = "stube:photos:album:1";
const LIBRARY = "Already in your library";
const photo = (name = "a.jpg", size = 3): File =>
  new File([new Uint8Array(size)], name, {
    type: "image/jpeg",
    lastModified: 0,
  });

function setup(
  server = fakeServer(),
  hash: (file: File) => Promise<string | null> = () => Promise.resolve(HASH),
) {
  const progress = vi.fn();
  let clock = 0;
  const queue = new UploadQueue({
    hash,
    now: () => clock,
    pause: (ms) => {
      clock += ms;
      return Promise.resolve();
    },
    retryDelay: () => 0,
  });
  queue.attach({ api: server.api, progress });
  queue.usePageHome(ROOT);
  const states = () => queue.items.map((item) => item.state);
  return { server, queue, progress, states };
}

const FILES = "POST /api/files/v1/files";
const UPLOADS = "POST /api/v1/uploads";
const ADDS = "POST /api/photos/v1/albums/";

describe("UploadQueue", () => {
  it("uploads_a_file_with_its_own_time", async () => {
    const { server, queue, states, progress } = setup();
    queue.add([photo()]);
    await queue.idle();
    expect(states()).toEqual(["done"]);
    expect(server.routes(FILES)[0]?.body).toMatchObject({
      name: "a.jpg",
      on_conflict: "rename",
      modified_at: "1970-01-01T00:00:00.000Z",
    });
    expect(progress).toHaveBeenLastCalledWith("photos-upload", null);
  });

  it("unsupported_file_is_named_and_not_sent", async () => {
    const { server, queue } = setup();
    queue.add([new File(["x"], "a.pdf", { type: "application/pdf" })]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject({
      name: "a.pdf",
      state: "failed",
      retryable: false,
      note: "Not a photo or video that Photos can show",
    });
    expect(server.calls).toEqual([]);
  });

  it("an_empty_file_is_refused_and_not_sent", async () => {
    const { server, queue } = setup();
    queue.add([photo("empty.jpg", 0)]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject({
      name: "empty.jpg",
      state: "failed",
      retryable: false,
      note: "This file is empty",
    });
    expect(server.calls).toEqual([]);
  });

  it("check_runs_for_every_batch", async () => {
    const { server, queue } = setup();
    queue.add([photo()]);
    await queue.idle();
    queue.add([photo("b.jpg")]);
    await queue.idle();
    expect(server.routes("POST /api/files/v1/folders")).toHaveLength(2);
  });

  it("cancelled_batch_creates_nothing", async () => {
    const server = fakeServer({ shared: [ROOT] });
    const { queue, states } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    expect(states()).toEqual(["held"]);
    queue.cancelHeld();
    await queue.idle();
    expect(server.routes("POST /api/files/")).toEqual([]);
    expect(states()).toEqual(["cancelled"]);
  });

  it("shared_home_is_checked_once_for_the_batch", async () => {
    const { server, queue, states } = setup(fakeServer({ shared: [ROOT] }));
    queue.add(["a", "b", "c", "d", "e"].map((n) => photo(`${n}.jpg`)));
    await queue.idle();
    expect(states()).toEqual(Array(5).fill("held"));
    expect(server.routes("GET /api/v1/shares")).toHaveLength(1);
  });

  it("upload_anyway_sends_what_was_held", async () => {
    const { queue, states } = setup(fakeServer({ shared: [ROOT] }));
    queue.add([photo()]);
    await queue.idle();
    queue.uploadAnyway();
    await queue.idle();
    expect(states()).toEqual(["done"]);
  });

  it("known_content_is_not_sent", async () => {
    const server = fakeServer();
    server.found[HASH] = "stube:photos:asset:old";
    const { queue } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject({ state: "done", note: LIBRARY });
    expect(server.routes(UPLOADS)).toEqual([]);
  });

  it("identical_files_upload_once", async () => {
    const { server, queue, states } = setup();
    queue.add([photo("a.jpg"), photo("copy.jpg")]);
    await queue.idle();
    expect(states()).toEqual(["done", "done"]);
    expect(server.routes(FILES)).toHaveLength(1);
  });

  it("unseen_copy_uploads_as_new", async () => {
    // The lookup names nothing the person cannot see, so another member's copy is unknown.
    const { server, queue } = setup();
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]?.note).toBeNull();
    expect(server.routes(FILES)).toHaveLength(1);
  });

  it("taken_name_is_renamed", async () => {
    let n = 0;
    const { server, queue, states } = setup(fakeServer(), () =>
      Promise.resolve((n += 1).toString().repeat(64)),
    );
    queue.add([photo("a.jpg", 3), photo("a.jpg", 4)]);
    await queue.idle();
    expect(states()).toEqual(["done", "done"]);
    expect(server.routes(FILES).map((call) => call.body)).toMatchObject([
      { name: "a.jpg", on_conflict: "rename" },
      { name: "a.jpg", on_conflict: "rename" },
    ]);
  });

  it("lost_create_keeps_its_key", async () => {
    const server = fakeServer();
    let lost = true;
    server.answer.on = (call) => {
      if (call.route !== FILES || !lost) return null;
      lost = false;
      return server.problem(502);
    };
    const { queue, states } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    expect(states()).toEqual(["failed"]);
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    const [first, second] = server.routes(FILES);
    expect(second?.key).toBe(first?.key);
    // The bytes are with the server already.
    expect(server.routes(UPLOADS)).toHaveLength(1);
    expect(states()).toEqual(["done"]);
  });

  it("retry_after_sharing_does_not_use_the_shared_folder", async () => {
    const shared: string[] = [];
    const server = fakeServer({ shared });
    let lost = true;
    server.answer.on = (call) =>
      call.route === FILES && lost ? server.problem(503) : null;
    const { queue, states } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    expect(states()).toEqual(["failed"]);

    lost = false;
    shared.push(folder("Uploaded to Photos"));
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(states()).toEqual(["done"]);
    const [first, second] = server.routes(FILES);
    expect(second?.body).toMatchObject({
      parent: folder("Uploaded to Photos (2)"),
    });
    // Another body may not go under the key of the first.
    expect(second?.key).not.toBe(first?.key);
  });

  it("retry_with_a_home_shared_since_waits_for_upload_anyway", async () => {
    const shared: string[] = [];
    const server = fakeServer({ shared });
    let lost = true;
    server.answer.on = (call) =>
      call.route === FILES && lost ? server.problem(503) : null;
    const { queue, states } = setup(server);
    queue.add([photo()]);
    await queue.idle();

    lost = false;
    shared.push(ROOT);
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(states()).toEqual(["held"]);
    expect(server.routes(FILES)).toHaveLength(1);
  });

  it("busy_while_waiting_for_the_album", async () => {
    const server = fakeServer();
    server.answer.indexes = false;
    let busy: boolean | null = null;
    const queue: UploadQueue = new UploadQueue({
      hash: () => Promise.resolve(HASH),
      pause: () => {
        busy = queue.busy && queue.items[0]?.state === "adding";
        server.found[HASH] = "stube:photos:asset:new";
        return Promise.resolve();
      },
    });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.usePageHome(ROOT);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(busy).toBe(true);
    expect(queue.busy).toBe(false);
  });

  it("more_files_keep_the_failed_rows", async () => {
    const { server, queue, states } = setup();
    let large = true;
    server.answer.on = (call) =>
      call.route === UPLOADS && large ? server.problem(413) : null;
    queue.add([photo("a.jpg")]);
    await queue.idle();
    large = false;
    queue.add([photo("b.jpg")]);
    await queue.idle();
    queue.add([photo("c.jpg")]);
    await queue.idle();
    expect(queue.items.map((item) => item.name)).toEqual(["a.jpg", "c.jpg"]);
    expect(states()).toEqual(["failed", "done"]);
  });

  it("a_blob_the_server_dropped_is_sent_again", async () => {
    const { server, queue, states } = setup();
    let gone = true;
    server.answer.on = (call) =>
      call.route === FILES && gone ? server.problem(404) : null;
    queue.add([photo()]);
    await queue.idle();
    expect(states()).toEqual(["failed"]);
    gone = false;
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(states()).toEqual(["done"]);
    expect(server.routes(UPLOADS)).toHaveLength(2);
    expect(server.routes("PATCH ")).toHaveLength(2);
  });

  it("cancel_after_the_save_says_it_is_in_the_library", async () => {
    const server = fakeServer();
    server.answer.indexes = false;
    let clock = 0;
    const queue: UploadQueue = new UploadQueue({
      hash: () => Promise.resolve(HASH),
      // The watch for the asset asks on; its time has to run out.
      now: () => (clock += 1000),
      pause: () => {
        queue.cancel(queue.items[0]?.id ?? "");
        return Promise.resolve();
      },
    });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.usePageHome(ROOT);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(queue.items[0]).toMatchObject({
      state: "cancelled",
      note: "In your library, not in the album",
    });
    expect(server.routes(ADDS)).toEqual([]);
  });

  it("clear_empties_the_list_of_what_is_over", async () => {
    const { server, queue, states } = setup();
    server.answer.on = (call) =>
      call.route === FILES ? server.problem(503) : null;
    queue.add([photo("a.jpg"), new File(["x"], "b.pdf")]);
    queue.clear();
    // What still runs stays.
    expect(states()).toEqual(["uploading"]);
    await queue.idle();
    expect(states()).toEqual(["failed"]);
    queue.clear();
    expect(queue.items).toEqual([]);
  });

  it("cancel_leaves_the_others", async () => {
    const { queue, states } = setup();
    queue.add([photo("a.jpg"), photo("b.jpg")]);
    queue.cancel(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(states()).toEqual(["cancelled", "done"]);
  });

  it("too_large_fails_one_file", async () => {
    const server = fakeServer();
    server.answer.on = (call) =>
      call.route === UPLOADS && server.routes(UPLOADS).length === 1
        ? server.problem(413, {
            type: "urn:stube:problem:payload-too-large",
          })
        : null;
    const { queue, states } = setup(server, (file) =>
      Promise.resolve(file.name === "a.jpg" ? HASH : "b".repeat(64)),
    );
    queue.add([photo("a.jpg"), photo("b.jpg")]);
    await queue.idle();
    expect(states()).toEqual(["failed", "done"]);
    expect(queue.items[0]?.note).toBe("Too large");
  });

  it("full_storage_fails_the_queued_files", async () => {
    const server = fakeServer();
    server.answer.on = (call) =>
      call.route === UPLOADS
        ? server.problem(507, {
            type: "urn:stube:problem:insufficient-storage",
            scope: "household",
          })
        : null;
    const { queue, states } = setup(server, (file) =>
      Promise.resolve(file.name.repeat(13).slice(0, 64)),
    );
    const names = ["a", "b", "c", "d", "e"].map((n) => `${n}.jpg`);
    queue.add(names.map((name) => photo(name)));
    await queue.idle();
    expect(states()).toEqual(names.map(() => "failed"));
    expect(queue.items.every((item) => item.retryable)).toBe(true);
    expect(new Set(queue.items.map((item) => item.note))).toEqual(
      new Set([
        "This household's storage is full. Ask a household admin for more space.",
      ]),
    );
    expect(server.routes(UPLOADS).length).toBeLessThan(names.length);
  });

  it("known_content_joins_the_album", async () => {
    const server = fakeServer();
    server.found[HASH] = "stube:photos:asset:old";
    const { queue } = setup(server);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(server.routes(ADDS)[0]?.body).toEqual({
      assets: ["stube:photos:asset:old"],
    });
    expect(queue.items[0]).toMatchObject({ state: "done", note: LIBRARY });
  });

  it("late_asset_retries_only_the_album_step", async () => {
    const server = fakeServer();
    server.answer.indexes = false;
    const { queue } = setup(server);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(queue.items[0]).toMatchObject({
      state: "failed",
      note: "Uploaded, not yet in the album",
      retryable: true,
    });
    server.found[HASH] = "stube:photos:asset:new";
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(server.routes(FILES)).toHaveLength(1);
    expect(server.routes(ADDS)).toHaveLength(1);
  });

  it.each([403, 404])("denied_add_keeps_the_photo (%i)", async (status) => {
    const server = fakeServer();
    server.answer.on = (call) =>
      call.route.startsWith(ADDS) ? server.problem(status) : null;
    const { queue } = setup(server);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(queue.items[0]).toMatchObject({
      state: "failed",
      note: "Uploaded, but you can’t add to this album",
    });
    expect(server.routes("DELETE ")).toEqual([]);
  });

  it("skipped_asset_is_a_failed_add", async () => {
    const server = fakeServer();
    server.answer.on = (call) =>
      call.route.startsWith(ADDS)
        ? Response.json({
            added: [],
            skipped: [{ id: "stube:photos:asset:new", reason: "forbidden" }],
          })
        : null;
    const { queue } = setup(server);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(queue.items[0]?.state).toBe("failed");
  });

  it("lost_add_keeps_its_key", async () => {
    const server = fakeServer();
    let lost = true;
    server.answer.on = (call) => {
      if (!call.route.startsWith(ADDS) || !lost) return null;
      lost = false;
      return server.problem(502);
    };
    const { queue, states } = setup(server);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    const [first, second] = server.routes(ADDS);
    expect(second?.key).toBe(first?.key);
    expect(states()).toEqual(["done"]);
  });
});

describe("after a batch", () => {
  /** A queue whose assets exist only after `after` pauses of the watch; `Infinity` for never. */
  function late(after: number) {
    const server = fakeServer();
    server.answer.indexes = false;
    const hashes = ["b".repeat(64), "c".repeat(64)];
    const pauses: number[] = [];
    let clock = 0;
    const queue = new UploadQueue({
      hash: (file) =>
        Promise.resolve(hashes[file.name === "a.jpg" ? 0 : 1] ?? null),
      now: () => clock,
      pause: (ms) => {
        clock += ms;
        pauses.push(ms);
        if (pauses.length === after)
          for (const hash of hashes) server.found[hash] = `asset-${hash}`;
        return Promise.resolve();
      },
      retryDelay: () => 0,
    });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.usePageHome(ROOT);
    const landed = vi.fn();
    queue.onLanded(landed);
    const lookups = () => server.routes("POST /api/photos/v1/assets/lookup");
    return {
      server,
      queue,
      landed,
      pauses,
      lookups,
      hashes,
      clock: () => clock,
    };
  }

  it("asks_for_the_whole_batch_in_one_lookup_until_the_assets_exist", async () => {
    const { queue, landed, pauses, lookups, hashes } = late(3);
    queue.add([photo("a.jpg"), photo("b.jpg")]);
    await queue.idle();
    // The rows are over, and leaving loses nothing.
    expect(queue.items.map((item) => item.state)).toEqual(["done", "done"]);
    expect(queue.busy).toBe(false);
    await vi.waitFor(() => {
      expect(landed).toHaveBeenCalledTimes(1);
    });
    expect(pauses).toEqual([1000, 2000, 4000]);
    // One per file before its upload, then one for the batch per look.
    expect(lookups()).toHaveLength(6);
    expect(lookups().at(-1)?.body).toEqual({ blake3: hashes });
  });

  it("stops_asking_after_two_minutes", async () => {
    const { queue, landed, lookups, clock } = late(Infinity);
    queue.add([photo("a.jpg")]);
    await queue.idle();
    await vi.waitFor(() => {
      expect(clock()).toBeGreaterThanOrEqual(120_000);
    });
    const asked = lookups().length;
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(lookups()).toHaveLength(asked);
    expect(landed).not.toHaveBeenCalled();
  });

  it("does_not_watch_a_photo_the_library_already_had", async () => {
    const server = fakeServer();
    server.found[HASH] = "stube:photos:asset:old";
    const { queue } = setup(server);
    const landed = vi.fn();
    queue.onLanded(landed);
    queue.add([photo()]);
    await queue.idle();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(server.routes("POST /api/photos/v1/assets/lookup")).toHaveLength(1);
    expect(landed).not.toHaveBeenCalled();
  });
});

describe("a household switch under the queue", () => {
  /** The session now answers for another household, with its own home space. */
  function switchHousehold(server: ReturnType<typeof fakeServer>): void {
    const rest = server.answer.on.bind(server.answer);
    server.answer.on = (call) =>
      call.route === "GET /api/files/v1/spaces"
        ? Response.json({
            items: [{ kind: "home", root: "stube:files:folder:other" }],
          })
        : rest(call);
  }
  const SWITCHED =
    "You switched to another account or household. Reload this page, then choose the files again.";
  const switched = { state: "failed", note: SWITCHED, retryable: false };
  const ADD = "POST /api/photos/v1/albums/";

  /** Switches the household when the first call that starts with `route` arrives. */
  function switchAt(
    server: ReturnType<typeof fakeServer>,
    route: string,
    answer?: Response,
  ): void {
    const rest = server.answer.on.bind(server.answer);
    let done = false;
    server.answer.on = (call) => {
      if (done || !call.route.startsWith(route)) return rest(call);
      done = true;
      switchHousehold(server);
      return answer ?? rest(call);
    };
  }

  /** A queue whose household is switched while the first file is hashed. */
  function switching(server = fakeServer()) {
    let done = false;
    return setup(server, () => {
      if (!done) switchHousehold(server);
      done = true;
      return Promise.resolve(HASH);
    });
  }

  it("files_chosen_before_it_are_not_uploaded_into_the_other_household", async () => {
    const { server, queue } = switching();
    queue.add(["a", "b", "c", "d", "e"].map((n) => photo(`${n}.jpg`)));
    await queue.idle();
    expect(queue.items).toMatchObject(Array(5).fill(switched));
    expect(server.routes(UPLOADS)).toEqual([]);
    expect(server.routes(FILES)).toEqual([]);
  });

  // The lookup would answer for the other household's library.
  it("a_photo_the_other_household_has_is_not_reported_as_saved", async () => {
    const server = fakeServer();
    server.found[HASH] = "stube:photos:asset:theirs";
    const { queue } = switching(server);
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
  });

  it("no_file_is_created_after_a_switch_during_the_transfer", async () => {
    const server = fakeServer();
    switchAt(server, "PATCH ");
    const { queue } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
    expect(server.routes(FILES)).toEqual([]);
  });

  it("a_transfer_the_switch_broke_says_why", async () => {
    const server = fakeServer();
    switchAt(server, "PATCH ", new Response(null, { status: 404 }));
    const { queue } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
  });

  it("a_retry_after_a_switch_sends_nothing", async () => {
    const server = fakeServer();
    const rest = server.answer.on.bind(server.answer);
    server.answer.on = (call) =>
      call.route === FILES ? new Response(null, { status: 503 }) : rest(call);
    const { queue } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    switchHousehold(server);
    const posts = server.routes("POST ").length;
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
    // Not even a folder is made in the other household.
    expect(server.routes("POST ")).toHaveLength(posts);
  });

  it("upload_anyway_does_not_count_for_the_other_household", async () => {
    const server = fakeServer({ shared: [ROOT] });
    const { queue } = setup(server);
    queue.add([photo()]);
    await queue.idle();
    switchHousehold(server);
    queue.uploadAnyway();
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
    expect(server.routes("POST ")).toEqual([]);
  });

  it("files_chosen_after_the_switch_in_a_stale_tab_are_refused", async () => {
    const server = fakeServer();
    const { queue } = setup(server);
    switchHousehold(server);
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
    expect(server.routes("POST ")).toEqual([]);
  });

  it("a_page_of_another_household_than_its_session_takes_nothing", async () => {
    const server = fakeServer();
    const queue = new UploadQueue({ hash: () => Promise.resolve(HASH) });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.usePageHome(null);
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
    expect(server.routes("POST ")).toEqual([]);
  });

  it("an_unknown_home_space_refuses_the_files_instead_of_adopting_one", async () => {
    const server = fakeServer();
    const queue = new UploadQueue({ hash: () => Promise.resolve(HASH) });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.add([photo()]);
    await queue.idle();
    expect(queue.items[0]).toMatchObject({
      state: "failed",
      note: "Could not check where to upload. Try again.",
      retryable: true,
    });
    expect(server.calls).toEqual([]);
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(queue.items[0]?.state).toBe("failed");
    queue.usePageHome(ROOT);
    queue.retry(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(queue.items[0]?.state).toBe("done");
  });

  it("nothing_is_added_to_an_album_after_a_switch", async () => {
    const server = fakeServer();
    switchAt(server, FILES);
    const { queue } = setup(server);
    queue.add([photo()], { album: ALBUM });
    await queue.idle();
    expect(queue.items[0]).toMatchObject(switched);
    expect(server.routes(ADD)).toEqual([]);
  });
});

describe("preparing a file", () => {
  it("shows_the_read_fraction_until_the_first_byte_is_sent", async () => {
    let finish: () => void = () => undefined;
    let report: (fraction: number) => void = () => undefined;
    const server = fakeServer();
    const queue = new UploadQueue({
      hash: (_file, _signal, onRead) =>
        new Promise((resolve) => {
          report = onRead ?? report;
          finish = () => {
            resolve(HASH);
          };
        }),
    });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.usePageHome(ROOT);
    queue.add([photo()]);
    await vi.waitFor(() => {
      expect(queue.items[0]?.preparing).toBe(0);
    });
    report(0.4);
    expect(queue.items[0]).toMatchObject({ preparing: 0.4, sent: 0 });
    finish();
    await queue.idle();
    expect(queue.items[0]).toMatchObject({ state: "done", preparing: null });
  });

  it("cancel_stops_the_reading", async () => {
    let stopped = false;
    const server = fakeServer();
    const queue = new UploadQueue({
      hash: (_file, signal) =>
        new Promise((_resolve, reject) => {
          signal.addEventListener("abort", () => {
            stopped = true;
            reject(signal.reason as Error);
          });
        }),
    });
    queue.attach({ api: server.api, progress: vi.fn() });
    queue.usePageHome(ROOT);
    queue.add([photo()]);
    await vi.waitFor(() => {
      expect(queue.items[0]?.preparing).toBe(0);
    });
    queue.cancel(queue.items[0]?.id ?? "");
    await queue.idle();
    expect(stopped).toBe(true);
    expect(queue.items[0]).toMatchObject({
      state: "cancelled",
      preparing: null,
    });
    expect(server.routes(UPLOADS)).toEqual([]);
  });
});
