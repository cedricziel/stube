import type { ProgressState } from "@stube/sdk";
import { waitFor } from "@testing-library/dom";
import { describe, expect, it } from "vitest";
import { UploadQueue } from "../src/upload.ts";
import { folderId, problem } from "./fixtures.ts";
import {
  type FakeServer,
  fakeServer,
  fileOf,
  hashOf,
} from "./upload-server.ts";

const DOCS = folderId(3);
const HASH = "ab".repeat(32);

function setup(options: { parallel?: number } = {}) {
  const server = fakeServer();
  const progress: (ProgressState | null)[] = [];
  const queue = new UploadQueue({
    chunkSize: 4,
    hash: () => Promise.resolve(HASH),
    retryDelay: () => 0,
    ...options,
  });
  queue.attach({
    api: server.api,
    progress: (_, state) => progress.push(state),
  });
  return { server, queue, progress };
}

describe("UploadQueue", () => {
  it("interrupted_upload_resumes_from_server_offset", async () => {
    const { server, queue, progress } = setup();
    let dropped = false;
    server.onAppend = (id, offset) => {
      if (offset !== 4 || dropped) return;
      // The server keeps two bytes of the chunk, then the connection drops.
      dropped = true;
      const stored = server.uploads.get(id);
      if (!stored) throw new Error("no upload");
      stored.bytes.push(new Uint8Array(2).fill(7));
      stored.offset = 6;
      throw new TypeError("Failed to fetch");
    };

    queue.add([{ file: fileOf("video.mp4", 10), parent: DOCS }]);
    await queue.idle();

    expect(
      server.log.filter((l) => l.startsWith("PATCH") || l.startsWith("HEAD")),
    ).toEqual([
      "PATCH /api/v1/uploads/u1 @0",
      "PATCH /api/v1/uploads/u1 @4",
      "HEAD /api/v1/uploads/u1",
      "PATCH /api/v1/uploads/u1 @6",
    ]);
    expect(server.files).toEqual([
      {
        parent: DOCS,
        name: "video.mp4",
        blob: hashOf([new Uint8Array(10).fill(7)]),
        media_type: "application/octet-stream",
        on_conflict: "rename",
        modified_at: "2026-11-30T00:00:00.000Z",
      },
    ]);
    expect(server.uploads.get("u1")?.blake3).toBe(HASH);
    // Finished uploads leave the list once the queue empties.
    expect(queue.items).toEqual([]);
    expect(progress.at(-1)).toBeNull();
    expect(progress.at(-2)).toEqual({
      label: "Uploading 1 file",
      done: 10,
      total: 10,
    });
  });

  const ACCOUNT_FULL =
    "Your storage is full. Delete files for good or ask a household admin for more space.";

  it("quota_error_pauses_queue", async () => {
    const { server, queue, progress } = setup({ parallel: 1 });
    server.onCreate = (length) =>
      length === 20
        ? problem(
            507,
            "urn:stube:problem:insufficient-storage",
            "Insufficient storage",
            { scope: "account" },
          )
        : undefined;

    queue.add([
      { file: fileOf("a.jpg", 5), parent: DOCS },
      { file: fileOf("big.mov", 20), parent: DOCS },
      { file: fileOf("c.jpg", 5), parent: DOCS },
    ]);
    await queue.idle();

    expect(queue.paused).toBe(true);
    expect(queue.items.map((i) => [i.name, i.state, i.error])).toEqual([
      ["a.jpg", "done", null],
      ["big.mov", "failed", ACCOUNT_FULL],
      ["c.jpg", "queued", null],
    ]);
    expect(progress.at(-1)?.label).toBe(`Uploads paused: ${ACCOUNT_FULL}`);

    // Space freed: retrying the failed file resumes the queue.
    server.onCreate = null;
    const big = queue.items[1];
    if (!big) throw new Error("no item");
    queue.retry(big.id);
    await queue.idle();
    expect(queue.paused).toBe(false);
    expect(server.files.map((f) => f.name)).toEqual([
      "a.jpg",
      "big.mov",
      "c.jpg",
    ]);
    expect(progress.at(-1)).toBeNull();
  });

  it("runs_at_most_three_uploads_at_once", async () => {
    const { server, queue } = setup();
    queue.add(
      Array.from({ length: 6 }, (_, i) => ({
        file: fileOf(`f${String(i)}.bin`, 12),
        parent: DOCS,
      })),
    );
    await queue.idle();
    expect(server.maxInFlight).toBe(3);
    expect(server.files).toHaveLength(6);
  });

  it("dropped_folder_tree_is_recreated", async () => {
    const { server, queue } = setup();
    // `Trip` already exists; the queue reuses it.
    server.folders.push({ parent: DOCS, name: "Trip", id: folderId(800) });

    queue.add([
      { file: fileOf("cover.jpg", 3), parent: DOCS, path: ["Trip"] },
      { file: fileOf("a.jpg", 3), parent: DOCS, path: ["Trip", "Day 1"] },
      { file: fileOf("b.jpg", 3), parent: DOCS, path: ["Trip", "Day 1"] },
      { file: fileOf("c.jpg", 3), parent: DOCS, path: ["Trip", "Day 2"] },
    ]);
    await queue.idle();

    const day = (name: string) =>
      server.folders.find((f) => f.name === name && f.parent === folderId(800))
        ?.id;
    expect(server.folders.map((f) => f.name).sort()).toEqual([
      "Day 1",
      "Day 2",
      "Trip",
    ]);
    expect(
      server.files
        .map((f) => [f.name, f.parent])
        .sort(([a], [b]) => String(a).localeCompare(String(b))),
    ).toEqual([
      ["a.jpg", day("Day 1")],
      ["b.jpg", day("Day 1")],
      ["c.jpg", day("Day 2")],
      ["cover.jpg", folderId(800)],
    ]);
  });

  it("cancel_deletes_the_server_upload", async () => {
    const { server, queue } = setup();
    server.onAppend = () => {
      const item = queue.items[0];
      if (item) queue.cancel(item.id);
    };
    queue.add([{ file: fileOf("a.bin", 12), parent: DOCS }]);
    await queue.idle();
    expect(queue.items).toEqual([]);
    expect(server.log).toContain("DELETE /api/v1/uploads/u1");
    expect(server.files).toEqual([]);
  });

  it("clear_drops_failed_uploads_and_the_tray_entry", async () => {
    const { server, queue, progress } = setup();
    server.onCreate = () =>
      problem(507, "urn:stube:problem:insufficient-storage", "Full");
    queue.add([{ file: fileOf("a.bin", 4), parent: DOCS }]);
    await queue.idle();
    expect(queue.items.map((item) => item.state)).toEqual(["failed"]);
    queue.clear();
    expect(queue.items).toEqual([]);
    expect(queue.paused).toBe(false);
    expect(progress.at(-1)).toBeNull();
  });

  it("outage_outlasting_one_retry_still_resumes", async () => {
    const { server, queue } = setup();
    // The connection drops on the second append and stays down for two more requests.
    let down = 0;
    server.onRequest = (method) => {
      if (method === "PATCH" && server.log.length === 3 && down === 0) down = 3;
      if (down === 0) return undefined;
      down -= 1;
      throw new TypeError("Failed to fetch");
    };
    queue.add([{ file: fileOf("a.bin", 10), parent: DOCS }]);
    await queue.idle();
    expect(server.files.map((f) => f.name)).toEqual(["a.bin"]);
  });

  it("gateway_error_is_retried", async () => {
    const { server, queue } = setup();
    let failed = false;
    server.onRequest = (method) => {
      if (method !== "PATCH" || failed) return undefined;
      failed = true;
      return problem(502, "about:blank", "Bad gateway");
    };
    queue.add([{ file: fileOf("a.bin", 6), parent: DOCS }]);
    await queue.idle();
    expect(server.files.map((f) => f.name)).toEqual(["a.bin"]);
  });

  it("retry_after_expiry_starts_a_new_upload", async () => {
    const { server, queue } = setup({ parallel: 1 });
    // The first upload stops after one chunk, then expires on the server.
    server.onAppend = (id, offset) => {
      if (offset !== 4) return undefined;
      server.uploads.delete(id);
      return problem(404, "urn:stube:problem:not-found", "Not found");
    };
    queue.add([{ file: fileOf("a.bin", 8), parent: DOCS }]);
    await queue.idle();
    const item = queue.items[0];
    expect(item?.state).toBe("failed");

    server.onAppend = null;
    if (item) queue.retry(item.id);
    await queue.idle();
    expect(
      server.log.filter((l) => l.startsWith("POST /api/v1/uploads")),
    ).toHaveLength(2);
    expect(server.files.map((f) => f.name)).toEqual(["a.bin"]);
  });

  it("resume_after_quota_requeues_its_failures", async () => {
    const { server, queue } = setup();
    server.onCreate = () =>
      problem(507, "urn:stube:problem:insufficient-storage", "Full");
    queue.add([
      { file: fileOf("a.bin", 4), parent: DOCS },
      { file: fileOf("b.bin", 4), parent: DOCS },
    ]);
    await queue.idle();
    expect(queue.items.map((i) => i.state)).toEqual(["failed", "failed"]);

    server.onCreate = null;
    queue.resume();
    await queue.idle();
    expect(server.files.map((f) => f.name).sort()).toEqual(["a.bin", "b.bin"]);
  });

  it("folder_name_taken_by_a_file_fails_the_upload", async () => {
    const { server, queue } = setup();
    server.onRequest = (method, path) =>
      method === "POST" && path === "/api/files/v1/folders"
        ? problem(409, "urn:stube:problem:files:name-conflict", "Taken", {
            existing: "stube:files:file:0190aa00-0000-7000-8000-000000000077",
          })
        : undefined;
    queue.add([{ file: fileOf("a.bin", 4), parent: DOCS, path: ["Photos"] }]);
    await queue.idle();
    expect(queue.items.map((i) => [i.state, i.error])).toEqual([
      ["failed", "Taken"],
    ]);
    expect(server.files).toEqual([]);
  });

  it.each([
    ["files", [], "name", " notes.txt", "The name “ notes.txt”"],
    ["folders", ["Trip "], "folder", "a.bin", "The folder name “Trip ”"],
  ])(
    "refused_name_of_%s_says_why_and_offers_no_retry",
    async (route, path, _, name, subject) => {
      const { server, queue } = setup();
      let refused = 0;
      server.onRequest = (method, url) => {
        if (method !== "POST" || url !== `/api/files/v1/${route}`)
          return undefined;
        refused += 1;
        return problem(
          400,
          "urn:stube:problem:validation",
          "Validation failed",
          {
            errors: [
              {
                pointer: "/name",
                detail: "must not start or end with whitespace",
              },
            ],
          },
        );
      };
      const [id] = queue.add([{ file: fileOf(name, 4), parent: DOCS, path }]);
      await queue.idle();
      expect(queue.items.at(0)).toMatchObject({
        state: "failed",
        retryable: false,
        error: `${subject} must not start or end with whitespace. Rename it and add it again.`,
      });

      queue.retry(id ?? "");
      await queue.idle();
      expect(refused).toBe(1);
    },
  );

  it("failed_empty_folders_are_reported", async () => {
    const { server, queue } = setup();
    server.onRequest = (method, path) =>
      method === "POST" && path === "/api/files/v1/folders"
        ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
        : undefined;
    const failed = await queue.createFolders(DOCS, [
      ["Trip", "Empty"],
      ["Old"],
    ]);
    expect(failed).toEqual(["Trip/Empty", "Old"]);
  });

  it("empty_dropped_folders_are_created", async () => {
    const { server, queue } = setup();
    void queue.createFolders(DOCS, [
      ["Trip", "Empty"],
      ["Trip", "Also empty"],
    ]);
    await waitFor(() => {
      expect(server.folders.map((f) => f.name).sort()).toEqual([
        "Also empty",
        "Empty",
        "Trip",
      ]);
    });
    // `Trip` is created once for both.
    expect(
      server.log.filter((l) => l === "POST /api/files/v1/folders"),
    ).toHaveLength(3);
  });

  /** Sends the queue's requests through a spy on the creates: their keys, and replies by hand. */
  function creates(server: FakeServer, queue: UploadQueue) {
    const keys: (string | null)[] = [];
    let answer: ((attempt: number) => Response | undefined) | null = null;
    queue.attach({
      progress: () => undefined,
      api: {
        mediaUrl: (path) => server.api.mediaUrl(path),
        fetch: (path, init) => {
          if (init?.method === "POST" && path === "/api/files/v1/files") {
            keys.push(new Headers(init.headers).get("Idempotency-Key"));
            const replaced = answer?.(keys.length);
            if (replaced) return Promise.resolve(replaced);
          }
          return server.api.fetch(path, init);
        },
      },
    });
    return {
      keys,
      answerWith: (fn: typeof answer) => {
        answer = fn;
      },
    };
  }

  it("lost_create_answer_is_retried_with_the_same_key", async () => {
    const { server, queue } = setup();
    const sent = creates(server, queue);
    // The server created the file, but the answer never arrived.
    sent.answerWith(() => {
      throw new TypeError("Failed to fetch");
    });
    const [id] = queue.add([{ file: fileOf("a.bin", 3), parent: DOCS }]);
    await queue.idle();
    expect(queue.items.at(0)?.state).toBe("failed");

    sent.answerWith(null);
    queue.retry(id ?? "");
    await queue.idle();
    expect(sent.keys).toHaveLength(2);
    expect(sent.keys[0]).toBeTruthy();
    expect(sent.keys[1]).toBe(sent.keys[0]);
  });

  it("refused_create_is_retried_with_a_fresh_key", async () => {
    const { server, queue } = setup();
    const sent = creates(server, queue);
    // The server stores a refusal, so repeating its key would only replay it.
    sent.answerWith(() =>
      problem(403, "urn:stube:problem:forbidden", "Forbidden"),
    );
    const [id] = queue.add([{ file: fileOf("a.bin", 3), parent: DOCS }]);
    await queue.idle();
    expect(queue.items.at(0)?.error).toBe("Forbidden");

    sent.answerWith(null);
    queue.retry(id ?? "");
    await queue.idle();
    expect(sent.keys).toHaveLength(2);
    expect(sent.keys[1]).not.toBe(sent.keys[0]);
    expect(server.files.map((f) => f.name)).toEqual(["a.bin"]);
  });

  describe("claims of files the host already uploaded", () => {
    const claim = (name: string, expires = "2099-01-01T00:00:00Z") => ({
      name,
      type: "application/pdf",
      blake3: HASH,
      size: 5,
      claimExpiresAt: expires,
    });

    it("claim_is_created_from_its_blob_without_sending_bytes", async () => {
      const { server, queue, progress } = setup();
      const [id] = queue.add([{ claim: claim("scan.pdf"), parent: DOCS }]);
      await queue.idle();

      expect(server.log).toEqual(["POST /api/files/v1/files"]);
      expect(server.files).toEqual([
        {
          parent: DOCS,
          name: "scan.pdf",
          blob: HASH,
          media_type: "application/pdf",
          on_conflict: "rename",
        },
      ]);
      // Nothing is uploading, so the tray is never told of it.
      expect(progress).toEqual([]);
      expect(queue.items.some((i) => i.id === id)).toBe(false);
    });

    it("lost_claim_create_answer_is_retried_with_the_same_key", async () => {
      const { server, queue } = setup();
      const sent = creates(server, queue);
      sent.answerWith(() => {
        throw new TypeError("Failed to fetch");
      });
      const [id] = queue.add([{ claim: claim("scan.pdf"), parent: DOCS }]);
      await queue.idle();
      expect(queue.items.at(0)).toMatchObject({
        state: "failed",
        retryable: true,
      });

      sent.answerWith(null);
      queue.retry(id ?? "");
      await queue.idle();
      expect(sent.keys).toHaveLength(2);
      expect(sent.keys[1]).toBe(sent.keys[0]);
      expect(server.files).toHaveLength(1);
    });

    it("refused_claim_create_can_be_retried_with_a_fresh_key", async () => {
      const { server, queue } = setup();
      const sent = creates(server, queue);
      sent.answerWith(() =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      );
      const [id] = queue.add([{ claim: claim("scan.pdf"), parent: DOCS }]);
      await queue.idle();
      expect(queue.items.at(0)).toMatchObject({
        error: "Forbidden",
        retryable: true,
      });

      sent.answerWith(null);
      queue.retry(id ?? "");
      await queue.idle();
      expect(sent.keys[1]).not.toBe(sent.keys[0]);
      expect(server.files).toHaveLength(1);
    });

    it("expired_claim_sends_nothing_and_cannot_be_retried", async () => {
      const { server, queue } = setup();
      const [id] = queue.add([
        { claim: claim("old.pdf", "2020-01-01T00:00:00Z"), parent: DOCS },
        { claim: claim("odd.pdf", "yesterday"), parent: DOCS },
      ]);
      await queue.idle();
      expect(server.log).toEqual([]);
      expect(queue.items.map((i) => [i.state, i.retryable, i.error])).toEqual([
        ["failed", false, "The shared file expired. Share it to Files again."],
        ["failed", false, "The shared file expired. Share it to Files again."],
      ]);

      queue.retry(id ?? "");
      await queue.idle();
      expect(server.log).toEqual([]);
    });

    it("claim_the_server_no_longer_knows_ends_without_a_retry", async () => {
      const { server, queue } = setup();
      const sent = creates(server, queue);
      sent.answerWith(() =>
        problem(404, "urn:stube:problem:not-found", "Not found"),
      );
      const [id] = queue.add([{ claim: claim("scan.pdf"), parent: DOCS }]);
      await queue.idle();
      expect(queue.items.at(0)).toMatchObject({
        state: "failed",
        retryable: false,
        error:
          "The shared file is no longer available. Share it to Files again.",
      });

      queue.retry(id ?? "");
      await queue.idle();
      expect(sent.keys).toHaveLength(1);
    });
  });

  describe("a folder that is uploaded again", () => {
    const again = (parallel = 1) => {
      const server = fakeServer();
      const said: string[] = [];
      const queue = new UploadQueue({
        parallel,
        chunkSize: 4,
        hash: async (file) =>
          hashOf([new Uint8Array(await file.arrayBuffer())]),
        retryDelay: () => 0,
      });
      queue.attach({
        api: server.api,
        progress: () => undefined,
        uploaded: (message) => said.push(message),
      });
      return { server, queue, said };
    };
    const tree = (sizes: readonly number[]) =>
      sizes.map((size, at) => ({
        file: fileOf(`n${String(at)}.md`, size),
        parent: DOCS,
        path: ["Notes"],
      }));
    const sent = (server: FakeServer) =>
      server.log.filter((line) => line.startsWith("PATCH")).length;

    it("sends_only_what_is_missing_and_says_so_once", async () => {
      const { server, queue, said } = again();
      queue.add(tree([1, 2, 3]));
      await queue.idle();
      // A new folder has nothing to ask about.
      expect(
        server.log.filter((l) => l === "POST /api/files/v1/files"),
      ).toHaveLength(3);
      expect(said).toEqual([]);

      const before = sent(server);
      queue.add(tree([1, 2, 3, 4, 5]));
      await queue.idle();
      expect(server.files.map((f) => f.name)).toEqual([
        "n0.md",
        "n1.md",
        "n2.md",
        "n3.md",
        "n4.md",
      ]);
      // Only the two new files are sent, the one of five bytes in two parts.
      expect(sent(server) - before).toBe(3);
      expect(said).toEqual(["2 files added, 3 were already here."]);

      queue.add(tree([1]));
      await queue.idle();
      expect(said.at(-1)).toBe("1 file was already here.");
      expect(queue.items).toEqual([]);
    });

    it("adds_a_changed_file_under_a_new_name_as_before", async () => {
      const { server, queue, said } = again();
      queue.add(tree([1]));
      await queue.idle();
      queue.add(tree([2]));
      await queue.idle();
      expect(server.files.map((f) => [f.name, f.on_conflict])).toEqual([
        ["n0.md", "rename"],
        ["n0.md", "rename"],
      ]);
      expect(said).toEqual([]);
    });

    it("adds_a_single_chosen_file_again", async () => {
      const { server, queue, said } = again();
      const one = { file: fileOf("one.md", 3), parent: DOCS };
      queue.add([one]);
      await queue.idle();
      queue.add([one]);
      await queue.idle();
      expect(server.files).toHaveLength(2);
      expect(server.files.some((f) => "skip_same" in f)).toBe(false);
      expect(said).toEqual([]);
    });
  });

  it("add_answers_the_item_ids_in_order", () => {
    const { queue } = setup();
    const ids = queue.add([
      { file: fileOf("a.bin", 1), parent: DOCS },
      { file: fileOf("b.bin", 1), parent: DOCS },
    ]);
    expect(ids).toHaveLength(2);
    expect(queue.items.map((i) => [i.id, i.name])).toEqual([
      [ids[0], "a.bin"],
      [ids[1], "b.bin"],
    ]);
  });
});
