import { blake3Hex } from "@stube/upload";
import { beforeEach, expect, it } from "vitest";
import { LibraryImport } from "../src/library-import.ts";
import { json, libraryServer, picked } from "./library-server.ts";
import { HOUSEHOLD, problem } from "./upload-fake.ts";

const FILES = "POST /api/files/v1/files";
const BACKUP = "Phone/IMG_1.JPG";
const picture = picked("Export/Trip/IMG_1.JPG", "A");
const details = picked("Export/Trip/IMG_1.JPG.json", json({ title: "IMG_1.JPG" }));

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
  made.attach({ api: server.api, household: HOUSEHOLD, progress: () => undefined });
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

const result = (made: LibraryImport, path = "Export/Trip/IMG_1.JPG") => made.receipt().find((l) => l.path === path);

it("details_from_a_part_that_was_damaged_come_with_the_second_run", async () => {
  // The first part has the picture, the second its details.
  const first = await done([picture, new File(["damaged"], "Export-002.zip")]);
  expect(result(first)?.note).toBe("No details found in the export");
  const second = await ready([picture, details]);
  expect(second.view).toMatchObject({ unfinished: true, summary: { known: 1, fresh: 0, detailing: 1, undetailed: 0 } });
  expect(Object.keys(server.files())).toEqual(["Imported library/Trip/IMG_1.JPG"]);
  await second.start();
  expect(second.view).toMatchObject({ phase: "finished", unfinished: false, summary: { undetailed: 0 } });
  expect(result(second)).toMatchObject({ result: "Details added", note: "" });
  const files = server.files();
  expect(files["Imported library/Trip/IMG_1.JPG.xmp"]).toContain("At the lake");
  expect(files["Imported library/Trip/IMG_1.JPG.xmp"]).toContain("<stube:supplement>True</stube:supplement>");
  expect(server.nodes.at(-1)?.body).toMatchObject({ private_home_only: true, on_conflict: "fail" });
  // A third run finds everything in place.
  const third = await ready([picture, details]);
  expect(third.view).toMatchObject({ unfinished: true, summary: { detailing: 0, undetailed: 0 } });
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

it.each(["IMG_1.JPG.xmp", "img_1.xmp"])("an_xmp_file_that_is_there_stays_and_is_said (%s)", async (name) => {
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
});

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
    void server.api.fetch("/api/files/v1/files", { method: "POST", body: JSON.stringify(call.body) });
    return null;
  };
  await made.start();
  expect(made.view).toMatchObject({ unfinished: false, summary: { undetailed: 0 } });
  expect(Object.keys(server.files())).toHaveLength(2);
});

it("nothing_is_written_where_others_can_see_it", async () => {
  await server.put(BACKUP, "A");
  await server.put("Phone/IMG_2.JPG", "B");
  server.state.shared.add(server.nodes.find((n) => n.name === "Phone")?.id ?? "");
  const made = await ready([picture, details, picked("Export/Trip/new.jpg", "N")]);
  expect(made.view.summary).toMatchObject({ detailing: 0, undetailed: 1, fresh: 1 });
  await made.start();
  // The others are imported all the same.
  expect(made.view).toMatchObject({ phase: "finished", summary: { undetailed: 1 } });
  expect(Object.keys(server.files())).not.toContain(`${BACKUP}.xmp`);
  expect(server.created()).toContain("new.jpg");
  expect(result(made)?.note).toContain("Other people can see its folder");
});

it("a_live_photo_from_a_phone_gets_details_once", async () => {
  await server.put("Phone/IMG_1.HEIC", "still");
  await server.put("Phone/IMG_1.MP4", "clip");
  const [still, clip] = [await blake3Hex(new Blob(["still"])), await blake3Hex(new Blob(["clip"]))];
  server.state.clips.set(clip, still);
  const video = picked("Export/Trip/IMG_1.MP4", "clip");
  const made = await done([
    picked("Export/Trip/IMG_1.HEIC", "still"),
    picked("Export/Trip/IMG_1.HEIC.json", json({ title: "IMG_1.HEIC" })),
    video,
  ]);
  expect(made.view.summary).toMatchObject({ undetailed: 0 });
  expect(Object.keys(server.files()).filter((path) => path.endsWith(".xmp"))).toEqual(["Phone/IMG_1.HEIC.xmp"]);
  // Without its picture in the export nothing says that the details are there.
  const alone = await ready([video, picked("Export/Trip/IMG_1.MP4.json", json({ title: "IMG_1.MP4" }))]);
  expect(alone.view.summary).toMatchObject({ undetailed: 1 });
});

it("a_stored_video_keeps_the_details_beside_it_and_its_date_is_not_claimed", async () => {
  await server.put("Phone/v.mp4", "V");
  server.state.taken.set(await blake3Hex(new Blob(["V"])), "2024-01-01T00:00:00Z");
  const files = [picked("Export/Trip/v.mp4", "V"), picked("Export/Trip/v.mp4.json", json({ title: "v.mp4" }))];
  await done(files);
  expect(server.files()["Phone/v.mp4.xmp"]).toContain("At the lake");
  for (const made of [await ready(files), await done(files)])
    expect(result(made, "Export/Trip/v.mp4")?.note).toContain("Photos shows another date for this video");
});

it("a_picture_photos_was_slow_with_still_gets_its_details", async () => {
  await done([picture]);
  const hash = await blake3Hex(new Blob(["A"]));
  // The next run starts before Photos has it, and meets the file itself.
  server.state.library.delete(hash);
  const made = await done([picture, details]);
  expect(server.files()["Imported library/Trip/IMG_1.JPG.xmp"]).toContain("At the lake");
  expect(server.created()).toEqual(["IMG_1.JPG"]);
  expect(made.view.unfinished).toBe(true);
});

it("a_failed_write_can_be_tried_again", async () => {
  await server.put(BACKUP, "A");
  const made = await ready([picture, details]);
  server.state.on = (call) => (call.route === FILES ? problem(422, { title: "No" }) : null);
  await made.start();
  expect(made.view).toMatchObject({ phase: "finished", unfinished: true, summary: { detailing: 0, undetailed: 1 } });
  expect(result(made)?.note).toBe("No");
  server.state.on = () => null;
  await made.start();
  expect(made.view).toMatchObject({ phase: "finished", unfinished: false, summary: { undetailed: 0 } });
  expect(server.files()[`${BACKUP}.xmp`]).toContain("At the lake");
});
