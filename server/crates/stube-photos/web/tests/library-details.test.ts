import { blake3Hex } from "@stube/upload";
import { beforeEach, expect, it } from "vitest";
import { LibraryImport } from "../src/library-import.ts";
import { json, libraryServer, picked } from "./library-server.ts";
import { HOUSEHOLD, problem } from "./upload-fake.ts";

const FILES = "POST /api/files/v1/files";
const BACKUP = "Phone/IMG_1.JPG";
const picture = picked("Export/Trip/IMG_1.JPG", "A");
const details = picked(
  "Export/Trip/IMG_1.JPG.json",
  json({ title: "IMG_1.JPG" }),
);

let server: ReturnType<typeof libraryServer>;
let clock = 0;
beforeEach(() => {
  server = libraryServer();
});

async function ready(files: File[]): Promise<LibraryImport> {
  const made = new LibraryImport({
    hash: () => Promise.resolve(null),
    now: () => clock,
    pause: (ms) => {
      clock += ms;
      return Promise.resolve();
    },
  });
  made.attach({
    api: server.api,
    household: HOUSEHOLD,
    progress: () => undefined,
  });
  await made.choose(files);
  expect(made.view).toMatchObject({ phase: "ready", reason: null });
  return made;
}

async function done(files: File[]): Promise<LibraryImport> {
  const made = await ready(files);
  await made.start();
  expect(made.view).toMatchObject({ phase: "finished", reason: null });
  return made;
}

const result = (made: LibraryImport, path = "Export/Trip/IMG_1.JPG") =>
  made.receipt().find((l) => l.path === path);

it("details_from_a_part_that_was_damaged_come_with_the_second_run", async () => {
  // The first part has the picture, the second its details.
  const first = await done([picture, new File(["damaged"], "Export-002.zip")]);
  expect(result(first)?.note).toBe("No details found in the export");
  const second = await ready([picture, details]);
  expect(second.view).toMatchObject({
    unfinished: true,
    summary: { known: 1, fresh: 0, detailing: 1, undetailed: 0 },
  });
  expect(Object.keys(server.files())).toEqual([
    "Imported library/Trip/IMG_1.JPG",
  ]);
  await second.start();
  expect(second.view).toMatchObject({
    phase: "finished",
    unfinished: false,
    summary: { undetailed: 0 },
  });
  expect(result(second)).toMatchObject({ result: "Details added", note: "" });
  const files = server.files();
  expect(files["Imported library/Trip/IMG_1.JPG.xmp"]).toContain("At the lake");
  expect(files["Imported library/Trip/IMG_1.JPG.xmp"]).toContain(
    "<stube:supplement>True</stube:supplement>",
  );
  expect(server.nodes.at(-1)?.body).toMatchObject({
    private_home_only: true,
    on_conflict: "fail",
  });
  // A third run finds everything in place.
  const third = await ready([picture, details]);
  expect(third.view).toMatchObject({
    unfinished: true,
    summary: { detailing: 0, undetailed: 0 },
  });
  await third.start();
  expect(Object.keys(server.files())).toHaveLength(2);
});

it("a_picture_from_a_phone_backup_gets_details_beside_it", async () => {
  await server.put(BACKUP, "A");
  const made = await done([picture, details]);
  expect(made.view.unfinished).toBe(false);
  expect(Object.keys(server.files()).sort()).toEqual([BACKUP, `${BACKUP}.xmp`]);
  expect(server.files()[BACKUP]).toBe("A");
});

it.each(["IMG_1.JPG.xmp", "img_1.xmp"])(
  "an_xmp_file_that_is_there_stays_and_is_said (%s)",
  async (name) => {
    await server.put(BACKUP, "A");
    await server.put(`Phone/${name}`, "from a photo editor");
    const made = await ready([picture, details]);
    expect(made.view.summary).toMatchObject({ detailing: 0, undetailed: 1 });
    expect(made.view.summary?.attention[0]).toEqual({
      path: "Export/Trip/IMG_1.JPG",
      note: "Another XMP file is beside it in Stube, so the details from the export are not added",
    });
    await made.start();
    expect(server.files()[`Phone/${name}`]).toBe("from a photo editor");
    expect(Object.keys(server.files())).toHaveLength(2);
    expect(result(made)?.result).toBe("Already in Stube");
  },
);

it("an_xmp_file_that_appears_in_between_stays", async () => {
  await server.put(BACKUP, "A");
  const made = await ready([picture, details]);
  let first = true;
  server.state.on = (call) => {
    if (call.route === FILES && first) {
      first = false;
      void server.put(`${BACKUP}.xmp`, "from a photo editor");
      return problem(409, { type: "urn:stube:problem:files:name-conflict" });
    }
    return null;
  };
  await made.start();
  expect(made.view.summary).toMatchObject({ undetailed: 1 });
  expect(server.files()[`${BACKUP}.xmp`]).toBe("from a photo editor");
});

it("another_tab_that_wrote_the_same_details_is_no_other_file", async () => {
  await server.put(BACKUP, "A");
  const made = await ready([picture, details]);
  let theirs = false;
  server.state.on = (call) => {
    if (call.route !== FILES || theirs) return null;
    theirs = true;
    void server.api.fetch("/api/files/v1/files", {
      method: "POST",
      body: JSON.stringify(call.body),
    });
    return null;
  };
  await made.start();
  expect(made.view).toMatchObject({
    unfinished: false,
    summary: { undetailed: 0 },
  });
  expect(Object.keys(server.files())).toHaveLength(2);
});

it("nothing_is_written_where_others_can_see_it", async () => {
  await server.put(BACKUP, "A");
  await server.put("Phone/IMG_2.JPG", "B");
  server.state.shared.add(
    server.nodes.find((n) => n.name === "Phone")?.id ?? "",
  );
  const made = await ready([
    picture,
    details,
    picked("Export/Trip/new.jpg", "N"),
  ]);
  expect(made.view.summary).toMatchObject({
    detailing: 0,
    undetailed: 1,
    fresh: 1,
  });
  await made.start();
  // The others are imported all the same.
  expect(made.view).toMatchObject({
    phase: "finished",
    summary: { undetailed: 1 },
  });
  expect(Object.keys(server.files())).not.toContain(`${BACKUP}.xmp`);
  expect(server.created()).toContain("new.jpg");
  expect(result(made)?.note).toContain("Other people can see it");
});

it("a_live_photo_from_a_phone_gets_details_once", async () => {
  await server.put("Phone/IMG_1.HEIC", "still");
  await server.put("Phone/IMG_1.MP4", "clip");
  const [still, clip] = [
    await blake3Hex(new Blob(["still"])),
    await blake3Hex(new Blob(["clip"])),
  ];
  server.state.clips.set(clip, still);
  const video = picked("Export/Trip/IMG_1.MP4", "clip");
  const made = await done([
    picked("Export/Trip/IMG_1.HEIC", "still"),
    picked("Export/Trip/IMG_1.HEIC.json", json({ title: "IMG_1.HEIC" })),
    video,
  ]);
  expect(made.view.summary).toMatchObject({ undetailed: 0 });
  expect(
    Object.keys(server.files()).filter((path) => path.endsWith(".xmp")),
  ).toEqual(["Phone/IMG_1.HEIC.xmp"]);
  // Without its picture in the export nothing says that the details are there.
  const alone = await ready([
    video,
    picked("Export/Trip/IMG_1.MP4.json", json({ title: "IMG_1.MP4" })),
  ]);
  expect(alone.view.summary).toMatchObject({ undetailed: 1 });
});

it("a_stored_video_keeps_the_details_beside_it_and_its_date_is_not_claimed", async () => {
  await server.put("Phone/v.mp4", "V");
  server.state.taken.set(
    await blake3Hex(new Blob(["V"])),
    "2024-01-01T00:00:00Z",
  );
  const files = [
    picked("Export/Trip/v.mp4", "V"),
    picked("Export/Trip/v.mp4.json", json({ title: "v.mp4" })),
  ];
  await done(files);
  expect(server.files()["Phone/v.mp4.xmp"]).toContain("At the lake");
  for (const made of [await ready(files), await done(files)])
    expect(result(made, "Export/Trip/v.mp4")?.note).toContain(
      "Photos shows another date for this video",
    );
});

it("a_picture_photos_was_slow_with_gets_its_details_once_photos_has_it", async () => {
  await done([picture]);
  const hash = await blake3Hex(new Blob(["A"]));
  const asset = server.state.library.get(hash) ?? "";
  // The next run starts before Photos has it, and meets the file itself.
  server.state.library.delete(hash);
  const made = await done([picture, details]);
  expect(server.created()).toEqual(["IMG_1.JPG"]);
  // Nobody can say yet who sees it.
  expect(Object.keys(server.files())).toHaveLength(1);
  expect(made.view.unfinished).toBe(true);
  server.state.library.set(hash, asset);
  await made.start();
  expect(server.files()["Imported library/Trip/IMG_1.JPG.xmp"]).toContain(
    "At the lake",
  );
  expect(made.view.unfinished).toBe(false);
});

it("a_failed_write_can_be_tried_again", async () => {
  await server.put(BACKUP, "A");
  const made = await ready([picture, details]);
  server.state.on = (call) =>
    call.route === FILES ? problem(422, { title: "No" }) : null;
  await made.start();
  expect(made.view).toMatchObject({
    phase: "finished",
    unfinished: true,
    summary: { detailing: 0, undetailed: 1 },
  });
  expect(result(made)?.note).toBe("No");
  server.state.on = () => null;
  await made.start();
  expect(made.view).toMatchObject({
    phase: "finished",
    unfinished: false,
    summary: { undetailed: 0 },
  });
  expect(server.files()[`${BACKUP}.xmp`]).toContain("At the lake");
});

it("nothing_is_written_beside_a_picture_that_others_see_through_a_share", async () => {
  await server.put(BACKUP, "A");
  const hash = await blake3Hex(new Blob(["A"]));
  server.state.seen.add(hash);
  const made = await ready([picture, details]);
  expect(made.view.summary).toMatchObject({ detailing: 0, undetailed: 1 });
  expect(result(made)?.note).toContain("Other people can see it");
  await made.start();
  expect(Object.keys(server.files())).toEqual([BACKUP]);
  expect(made.view.summary).toMatchObject({ undetailed: 1 });

  // Shared after the places were looked up again, just before the write.
  server.state.seen.clear();
  const late = await ready([picture, details]);
  expect(late.view.summary).toMatchObject({ detailing: 1 });
  let asked = 0;
  server.state.on = (call) => {
    if (
      call.route.startsWith("GET /api/photos/v1/assets/") &&
      (asked += 1) === 2
    )
      server.state.seen.add(hash);
    return null;
  };
  await late.start();
  expect(Object.keys(server.files())).toEqual([BACKUP]);
  expect(result(late)?.note).toContain("Other people can see it");
});

it("a_server_that_cannot_say_who_sees_it_gets_no_details", async () => {
  await server.put(BACKUP, "A");
  server.state.after = (call) =>
    call.route.startsWith("GET /api/photos/v1/assets/")
      ? Response.json({
          kind: "photo",
          taken_at: "2009-07-01T12:06:40Z",
          source: { file: server.nodes[1]?.id },
        })
      : null;
  const made = await done([picture, details]);
  expect(Object.keys(server.files())).toEqual([BACKUP]);
  expect(made.view.summary).toMatchObject({ undetailed: 1 });
});

it("a_stored_picture_gets_no_details_that_only_a_cut_name_gives_it", async () => {
  const name = "a_very_long_camera_name_that_goes_on_2019_0701x.jpg";
  const long = [
    picked(`Export/Trip/${name}`, "A"),
    picked(
      `Export/Trip/${name.slice(0, 46)}.json`,
      json({ title: name.replace("x.", "x and more.") }),
    ),
  ];
  await server.put(`Phone/${name}`, "A");
  const made = await done(long);
  expect(Object.keys(server.files())).toEqual([`Phone/${name}`]);
  expect(made.view.summary).toMatchObject({ undetailed: 1 });
  expect(result(made, `Export/Trip/${name}`)?.note).toContain(
    "may belong to another picture",
  );
  // A new picture gets them, and the next run finds them there.
  server = libraryServer();
  await done(long);
  expect(server.files()[`Imported library/Trip/${name}.xmp`]).toContain(
    "At the lake",
  );
  expect((await ready(long)).view.summary).toMatchObject({ undetailed: 0 });
});

it("details_that_an_editors_file_hides_are_not_called_added", async () => {
  await server.put(BACKUP, "A");
  await done([picture, details]);
  await server.put("Phone/IMG_1.xmp", "from a photo editor");
  const made = await ready([picture, details]);
  expect(made.view.summary).toMatchObject({ undetailed: 1 });
  expect(result(made)?.note).toContain("Another XMP file is beside it");
});

it.each([
  ["exif", true],
  ["override", true],
  ["file-time", false],
  ["file-name", false],
])("a_date_that_the_picture_keeps_is_said (%s)", async (source, said) => {
  await server.put(BACKUP, "A");
  const hash = await blake3Hex(new Blob(["A"]));
  server.state.taken.set(hash, "2024-01-01T00:00:00Z");
  server.state.dated.set(hash, source);
  const made = await done([picture, details]);
  expect(result(made)).toMatchObject({ result: "Details added" });
  expect(result(made)?.note.includes("keeps the date")).toBe(said);
});

it("one_stored_picture_that_keeps_failing_is_reported_and_the_rest_goes_on", async () => {
  await server.put(BACKUP, "A");
  await server.put("Phone/IMG_2.JPG", "B");
  const hash = await blake3Hex(new Blob(["A"]));
  server.state.on = (call) => (call.route.endsWith(hash) ? problem(500) : null);
  const second = [
    picked("Export/Trip/IMG_2.JPG", "B"),
    picked("Export/Trip/IMG_2.JPG.json", json()),
  ];
  const made = await ready([picture, details, ...second]);
  expect(made.view.summary).toMatchObject({ detailing: 1, undetailed: 1 });
  await made.start();
  expect(server.files()["Phone/IMG_2.JPG.xmp"]).toContain("At the lake");
  expect(result(made)?.note).toContain("Stube could not say where it is");
  expect(made.view).toMatchObject({
    unfinished: true,
    summary: { undetailed: 1 },
  });
  server.state.on = () => null;
  await made.start();
  expect(made.view).toMatchObject({
    unfinished: false,
    summary: { undetailed: 0 },
  });
});

it("a_lost_connection_keeps_the_hashes", async () => {
  await server.put(BACKUP, "A");
  let hashed = 0;
  const made = new LibraryImport({
    hash: () => {
      hashed += 1;
      return Promise.resolve(null);
    },
    pause: () => Promise.resolve(),
  });
  made.attach({
    api: server.api,
    household: HOUSEHOLD,
    progress: () => undefined,
  });
  server.state.on = (call) =>
    call.route.startsWith("GET /api/photos/v1/assets/")
      ? new TypeError("offline")
      : null;
  await made.choose([picture, details]);
  expect(made.view).toMatchObject({
    phase: "choose",
    again: true,
    reason: "The connection was lost",
  });
  server.state.on = () => null;
  await made.again();
  expect(made.view).toMatchObject({
    phase: "ready",
    reason: null,
    summary: { detailing: 1, known: 1 },
  });
  expect(hashed).toBe(1);
  // Another account must choose again.
  server.state.on = (call) =>
    call.route.startsWith("GET /api/photos/v1/assets/") ? problem(401) : null;
  await made.choose([picture, details]);
  expect(made.view).toMatchObject({ phase: "choose", again: false });
});
