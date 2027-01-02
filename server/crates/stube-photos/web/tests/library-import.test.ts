import { blake3Hex } from "@stube/upload";
import { beforeEach, describe, expect, it } from "vitest";
import { LibraryImport } from "../src/library-import.ts";
import { json, libraryServer, picked } from "./library-server.ts";
import { HOUSEHOLD, problem } from "./upload-fake.ts";

const YEAR = "Export/Photos from 2019";
const ALBUM = "Export/Holiday";
const FILES = "POST /api/files/v1/files";

const library = (): File[] => [
  picked(`${YEAR}/a.jpg`, "A"),
  picked(`${YEAR}/a.jpg.json`, json()),
  picked(`${YEAR}/b.jpg`, "B"),
  picked(`${ALBUM}/metadata.json`, JSON.stringify({ title: "Holiday" })),
  picked(`${ALBUM}/a.jpg`, "A"),
  picked(`${ALBUM}/c.mp4`, "C"),
];

let server: ReturnType<typeof libraryServer>;
let clock = 0;
beforeEach(() => {
  server = libraryServer();
});

function importer(): LibraryImport {
  const made = new LibraryImport({
    hash: () => Promise.resolve(null),
    now: () => clock,
    pause: (ms, signal) => {
      clock += ms;
      signal.throwIfAborted();
      return Promise.resolve();
    },
  });
  made.attach({
    api: server.api,
    household: HOUSEHOLD,
    progress: () => undefined,
  });
  return made;
}

async function ready(files = library()): Promise<LibraryImport> {
  const made = importer();
  await made.choose(files);
  expect(made.view.reason).toBeNull();
  expect(made.view.phase).toBe("ready");
  return made;
}

async function done(files = library()): Promise<LibraryImport> {
  const made = await ready(files);
  await made.start();
  expect(made.view.reason).toBeNull();
  expect(made.view.phase).toBe("finished");
  return made;
}

const posts = (): unknown[] =>
  server.state.calls.filter((c) => c.route === FILES);

describe("preview", () => {
  it("preview_counts_what_is_known", async () => {
    server.state.library.set(await blake3Hex(new Blob(["B"])), "asset");
    const made = await ready();
    expect(made.view.summary).toMatchObject({
      photos: 3,
      videos: 1,
      known: 1,
      copies: 1,
      fresh: 2,
      entries: 6,
    });
    expect(made.view.summary?.albums).toEqual([
      { title: "Holiday", count: 2, existing: false, note: null },
    ]);
    expect(made.view.summary?.attention.map((a) => a.path)).toEqual([
      `${ALBUM}/c.mp4`,
      `${YEAR}/b.jpg`,
    ]);
    expect(server.nodes).toEqual([]);
  });

  it("nothing_to_import_is_said", async () => {
    const made = importer();
    await made.choose([picked("A/readme.txt")]);
    expect(made.view).toMatchObject({
      phase: "choose",
      reason: "There are no photos or videos in this selection.",
    });
  });
});

describe("files", () => {
  it("details_go_before_the_picture", async () => {
    await done();
    const names = posts().map(
      (call) => (call as { body: { name: string } }).body.name,
    );
    expect(names.indexOf("a.jpg.xmp")).toBeLessThan(names.indexOf("a.jpg"));
    const files = server.files();
    expect(files["Imported library/Photos from 2019/a.jpg"]).toBe("A");
    expect(files["Imported library/Photos from 2019/a.jpg.xmp"]).toContain(
      "At the lake",
    );
    expect(server.nodes.find((n) => n.name === "a.jpg")?.body).toMatchObject({
      private_home_only: true,
      on_conflict: "fail",
      modified_at: "2009-07-01T12:06:40.000Z",
    });
  });

  it("identical_bytes_are_sent_once", async () => {
    await done();
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg", "c.mp4"]);
  });

  it("shared_home_imports_nothing", async () => {
    server.state.shared.add(server.state.home);
    const made = await ready();
    await made.start();
    expect(made.view.phase).toBe("stopped");
    expect(made.view.reason).toContain("Other people can see your home space");
    expect(server.nodes).toEqual([]);
    expect(server.albums).toEqual([]);
  });

  it("a_shared_import_folder_is_passed_over", async () => {
    await done([picked("Old/z.jpg", "Z")]);
    server.state.shared.add(
      server.nodes.find((n) => n.name === "Imported library")?.id ?? "",
    );
    await done();
    expect(Object.keys(server.files())).toContain(
      "Imported library (2)/Photos from 2019/a.jpg",
    );
  });

  it("a_taken_name_gets_a_piece_of_the_hash", async () => {
    await done([
      picked("Trip/a.jpg", "one"),
      picked("Trip/a.jpg.json", json({ description: "first" })),
    ]);
    await done([
      picked("Trip/a.jpg", "two"),
      picked("Trip/a.jpg.json", json({ description: "second" })),
    ]);
    const paths = Object.entries(server.files());
    const second = paths.find(([, text]) => text === "two")?.[0] ?? "";
    expect(second).toMatch(/^Imported library\/Trip\/a \([0-9a-f]{8}\)\.jpg$/);
    expect(server.files()[`${second}.xmp`]).toContain("second");
    expect(server.files()["Imported library/Trip/a.jpg.xmp"]).toContain(
      "first",
    );
  });

  it("an_existing_xmp_stays", async () => {
    await done();
    server.state.library.clear();
    const files = library();
    files[1] = picked(
      `${YEAR}/a.jpg.json`,
      json({ description: "Changed elsewhere" }),
    );
    await done(files);
    expect(
      server.files()["Imported library/Photos from 2019/a.jpg.xmp"],
    ).toContain("At the lake");
    expect(server.created()).toHaveLength(3);
  });

  it("switched_household_stops", async () => {
    const made = await ready();
    server.state.on = (call) => {
      if (call.route.startsWith("PATCH"))
        server.state.home = "stube:files:folder:elsewhere";
      return null;
    };
    await made.start();
    expect(made.view.reason).toContain(
      "You switched to another account or household",
    );
    expect(server.created()).toEqual([]);
    expect(server.albums).toEqual([]);
  });
});

describe("names", () => {
  it("the_name_photos_can_show_is_stored", async () => {
    const files = [
      picked("Trip/a.jfif", "same"),
      picked("Year/a.jpg", "same"),
      picked("Year/a.jpg.json", json()),
    ];
    const made = await done(files);
    expect(server.created()).toEqual(["a.jpg"]);
    expect(made.view.unfinished).toBe(false);
    expect(made.receipt().map((l) => [l.path, l.result, l.note])).toEqual([
      ["Trip/a.jfif", "Same as another item", ""],
      ["Year/a.jpg", "Imported", ""],
      ["Year/a.jpg.json", "Details", ""],
    ]);
  });

  it("another_tab_that_is_always_first_makes_nothing_fail", async () => {
    const made = await ready();
    // Another import of the same export creates each file just before this one does.
    let theirs = false;
    server.state.on = (call) => {
      if (call.route !== FILES || theirs) return null;
      theirs = true;
      void server.api.fetch("/api/files/v1/files", {
        method: "POST",
        body: JSON.stringify(call.body),
      });
      theirs = false;
      return null;
    };
    await made.start();
    expect(made.view).toMatchObject({ phase: "finished", unfinished: false });
    expect(made.receipt().map((l) => l.result)).not.toContain("Not imported");
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg", "c.mp4"]);
  });
});

describe("albums", () => {
  it("copies_join_every_album", async () => {
    await done();
    expect(server.albums.map((a) => [a.title, a.items.size])).toEqual([
      ["Holiday", 2],
    ]);
  });

  it("a_shared_album_is_never_used", async () => {
    server.albums.push(
      {
        id: "stube:photos:album:s",
        title: "Holiday",
        shared: true,
        items: new Set(),
      },
      {
        id: "stube:photos:album:l",
        title: "Holiday",
        shared: false,
        items: new Set(),
      },
    );
    server.state.linked.add("stube:photos:album:l");
    await done();
    expect(server.albums.map((a) => a.items.size)).toEqual([0, 0, 2]);
  });

  it("a_second_run_uses_the_same_album", async () => {
    await done();
    const made = await ready();
    expect(made.view.summary?.albums[0]?.existing).toBe(true);
    await made.start();
    expect(server.albums).toHaveLength(1);
    expect(server.created()).toHaveLength(3);
    expect(
      made.receipt().filter((l) => l.result === "Already in Stube"),
    ).toHaveLength(4);
  });

  it("late_photos_are_named_and_can_be_tried_again", async () => {
    const made = await ready();
    server.state.after = (call) => {
      if (call.route === FILES) server.state.library.clear();
      return null;
    };
    await made.start();
    expect(made.view).toMatchObject({ phase: "finished", unfinished: true });
    expect(
      made.receipt().some((l) => l.note === "Imported, but not in Photos yet"),
    ).toBe(true);
    for (const node of server.nodes)
      if (node.blake3)
        server.state.library.set(node.blake3, `asset-${node.blake3}`);
    await made.start();
    expect(made.view.unfinished).toBe(false);
    expect(server.albums[0]?.items.size).toBe(2);
  });
});

describe("live photos", () => {
  const pair = (): File[] => [
    picked(`${ALBUM}/metadata.json`, JSON.stringify({ title: "Holiday" })),
    picked(`${ALBUM}/IMG_1.HEIC`, "still"),
    picked(
      `${ALBUM}/IMG_1.HEIC.json`,
      json({ title: "IMG_1.HEIC", description: "" }),
    ),
    picked(`${ALBUM}/IMG_1.MP4`, "clip"),
  ];
  const complete = (made: LibraryImport): void => {
    expect(made.view.unfinished).toBe(false);
    expect(made.view.summary?.albums[0]?.note).toBeNull();
    expect(made.receipt().map((l) => l.note)).not.toContain(
      "Imported, but not in Photos yet",
    );
    expect(server.albums).toHaveLength(1);
    expect(server.albums[0]?.items.size).toBe(1);
  };

  it("both_halves_count_as_imported_at_once", async () => {
    server.state.pairs = true;
    const before = clock;
    const made = await done(pair());
    complete(made);
    expect(clock).toBe(before);
    expect(made.receipt().filter((l) => l.result === "Imported")).toHaveLength(
      2,
    );
  });

  it("a_second_import_sends_neither_half", async () => {
    server.state.pairs = true;
    await done(pair());
    const made = await ready(pair());
    expect(made.view.summary).toMatchObject({ known: 2, fresh: 0 });
    await made.start();
    complete(made);
    expect(server.created()).toEqual(["IMG_1.HEIC", "IMG_1.MP4"]);
  });

  it("a_pair_from_a_phone_backup_is_known", async () => {
    const [still, clip] = [
      await blake3Hex(new Blob(["still"])),
      await blake3Hex(new Blob(["clip"])),
    ];
    server.state.library.set(still, "phone-still").set(clip, "phone-clip");
    server.state.clips.set(clip, still);
    const made = await done(pair());
    complete(made);
    expect(server.created()).toEqual([]);
    expect([...(server.albums[0]?.items ?? [])]).toEqual(["phone-still"]);
  });

  it("a_pair_made_after_the_lookup_still_joins", async () => {
    const [still, clip] = [
      await blake3Hex(new Blob(["still"])),
      await blake3Hex(new Blob(["clip"])),
    ];
    server.state.on = (call) => {
      if (/^POST .*albums.*\/assets$/.test(call.route))
        server.state.clips.set(clip, still);
      return null;
    };
    complete(await done(pair()));
  });
});

describe("pictures others share", () => {
  it("get_an_own_copy", async () => {
    const hash = await blake3Hex(new Blob(["C"]));
    server.state.others.set(hash, "theirs");
    const made = await ready();
    expect(made.view.summary).toMatchObject({ known: 0, shared: 1, fresh: 3 });
    await made.start();
    expect(made.view.unfinished).toBe(false);
    expect(server.created()).toContain("c.mp4");
    expect([...(server.albums[0]?.items ?? [])]).not.toContain("theirs");
    expect((await ready()).view.summary).toMatchObject({
      known: 4,
      shared: 0,
      fresh: 0,
    });
  });
});

describe("interruptions", () => {
  it.each([
    problem(401, {
      type: "urn:stube:problem:unauthenticated",
      title: "Unauthenticated",
    }),
    // Signed in again in another tab: the page's own token no longer counts.
    problem(403, {
      type: "urn:stube:problem:web:csrf-failed",
      title: "CSRF check failed",
    }),
  ])("an_ended_session_stops_and_continue_goes_on (%#)", async (refusal) => {
    const made = await ready();
    let out = false;
    server.state.on = (call) => {
      out ||= (call.body as { name?: string }).name === "b.jpg";
      return out && (refusal.status === 401 || call.route.startsWith("POST"))
        ? refusal.clone()
        : null;
    };
    await made.start();
    expect(made.view).toMatchObject({
      phase: "stopped",
      reason: expect.stringContaining("Your session ended") as string,
      unfinished: true,
    });
    expect(made.receipt().map((l) => l.result)).not.toContain("Not imported");
    server.state.on = () => null;
    await made.start();
    expect(made.view).toMatchObject({ phase: "finished", unfinished: false });
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg", "c.mp4"]);
  });

  it("late_photos_without_an_album_are_not_done", async () => {
    const made = await ready([picked(`${YEAR}/b.jpg`, "B")]);
    server.state.after = (call) => {
      if (call.route === FILES) server.state.library.clear();
      return null;
    };
    await made.start();
    expect(made.view).toMatchObject({ phase: "finished", unfinished: true });
    server.state.library.set(await blake3Hex(new Blob(["B"])), "asset");
    await made.start();
    expect(made.view).toMatchObject({ phase: "finished", unfinished: false });
    expect(server.created()).toEqual(["b.jpg"]);
  });

  it("continue_sends_only_the_rest", async () => {
    const made = await ready();
    server.state.after = (call) => {
      if ((call.body as { name?: string }).name === "a.jpg") made.stop();
      return null;
    };
    await made.start();
    expect(made.view).toMatchObject({ phase: "stopped", reason: null });
    server.state.after = () => null;
    await made.start();
    expect(made.view.phase).toBe("finished");
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg", "c.mp4"]);
  });

  it("picking_the_export_again_sends_only_the_rest", async () => {
    const made = await ready();
    server.state.on = (call) =>
      (call.body as { name?: string }).name === "b.jpg"
        ? new TypeError("gone")
        : null;
    await made.start();
    expect(made.view).toMatchObject({
      phase: "stopped",
      reason: "The connection was lost",
    });
    server.state.on = () => null;
    await done();
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg", "c.mp4"]);
    expect(server.albums).toHaveLength(1);
  });

  it("lost_create_keeps_its_key", async () => {
    const lost = new Set<string>();
    const made = await ready();
    server.state.after = (call) => {
      const at = call.route + JSON.stringify(call.body);
      if (!call.route.startsWith("POST /api/files") || lost.has(at))
        return null;
      lost.add(at);
      return new TypeError("the answer is lost");
    };
    await made.start();
    expect(made.view.phase).toBe("finished");
    expect(server.created()).toHaveLength(3);
    expect(server.nodes.filter((n) => !n.blake3)).toHaveLength(3);
  });

  it("full_storage_stops", async () => {
    const made = await ready();
    server.state.on = (call) =>
      call.route === "POST /api/v1/uploads"
        ? problem(507, { type: "urn:stube:problem:insufficient-storage" })
        : null;
    await made.start();
    expect(made.view.reason).toContain("storage is full");
    server.state.on = () => null;
    await made.start();
    expect(made.view.phase).toBe("finished");
    expect(server.created()).toHaveLength(3);
  });

  it.each([
    ["account", "Your Stube storage is full. Free up space, then continue."],
    [
      "household",
      "This household's storage is full. Ask a household admin for more space.",
    ],
    [
      "instance",
      "The server is out of space. Ask whoever runs it to make room.",
    ],
  ])("says_which_storage_is_full for %s", async (scope, reason) => {
    const made = await ready();
    server.state.on = (call) =>
      call.route === "POST /api/v1/uploads"
        ? problem(507, {
            type: "urn:stube:problem:insufficient-storage",
            scope,
          })
        : null;
    await made.start();
    expect(made.view.reason).toBe(reason);
  });

  it("one_refused_file_leaves_the_others", async () => {
    const made = await ready();
    server.state.on = (call) =>
      call.route === FILES && (call.body as { name: string }).name === "b.jpg"
        ? problem(422, { title: "No" })
        : null;
    await made.start();
    expect(made.view).toMatchObject({ phase: "finished", unfinished: true });
    expect(
      made.receipt().find((l) => l.path === `${YEAR}/b.jpg`),
    ).toMatchObject({
      result: "Not imported",
      note: "No",
    });
    expect(server.created()).toHaveLength(2);
  });
});

it("the_summary_waits_for_the_end_of_a_run", async () => {
  const made = await ready();
  const seen: unknown[] = [];
  made.subscribe(() => {
    if (made.view.phase === "running") seen.push(made.view.summary);
  });
  await made.start();
  expect(seen.length).toBeGreaterThan(3);
  expect(seen.every((summary) => summary === null)).toBe(true);
  expect(made.view.summary).not.toBeNull();
});

it("receipt_adds_up", async () => {
  const files = [
    ...library(),
    picked("Export/index.html"),
    picked(`${YEAR}/gone.jpg.json`, json()),
    picked(`${YEAR}/t.jpg`, "T"),
    picked(`${YEAR}/t.jpg.json`, json({ trashed: true })),
    picked(`${YEAR}/old.wmv`, "W"),
    picked(`${YEAR}/empty.jpg`, ""),
  ];
  const made = await done(files);
  const receipt = made.receipt();
  expect(receipt.map((l) => l.path).sort()).toEqual(
    files.map((f) => f.webkitRelativePath).sort(),
  );
  expect(made.view.summary?.entries).toBe(files.length);
  const result = (name: string): string | undefined =>
    receipt.find((l) => l.path === `${YEAR}/${name}`)?.result;
  expect(result("old.wmv")).toBe("Kept in Files");
  expect(result("t.jpg")).toBe("Left out");
  expect(result("empty.jpg")).toBe("Not imported");
});
