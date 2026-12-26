import { ProblemError } from "@stube/sdk";
import { describe, expect, it } from "vitest";
import { accepted, findDestination } from "../src/upload-destination.ts";
import { fakeHome, folder, ROOT } from "./upload-fake.ts";

const NAME = "Uploaded to Photos";
const signal = new AbortController().signal;
const find = (home: ReturnType<typeof fakeHome>, acknowledged = false) =>
  findDestination(home.api, { acknowledged, signal });

describe("accepted", () => {
  it("extension_decides_without_a_type", () => {
    expect(accepted({ name: "a.HEIC", type: "" })).toBe(true);
    expect(accepted({ name: "a.cr3", type: "application/octet-stream" })).toBe(
      true,
    );
    expect(accepted({ name: "clip.mov", type: "video/quicktime" })).toBe(true);
  });

  it("other_types_are_refused", () => {
    expect(accepted({ name: "a.pdf", type: "application/pdf" })).toBe(false);
    expect(accepted({ name: "a.svg", type: "image/svg+xml" })).toBe(false);
    expect(accepted({ name: "jpg", type: "" })).toBe(false);
  });
});

describe("findDestination", () => {
  it("private_folder_is_reused", async () => {
    const home = fakeHome({ folders: [NAME] });
    await expect(find(home)).resolves.toEqual({ folder: folder(NAME) });
    expect(home.created).toEqual([]);
  });

  it("a_shared_or_linked_folder_is_passed_over_for_the_next_name", async () => {
    const second = `${NAME} (2)`;
    const home = fakeHome({
      folders: [NAME, second],
      shared: [folder(NAME)],
      linked: [folder(second)],
    });
    await expect(find(home)).resolves.toEqual({
      folder: folder(`${NAME} (3)`),
    });
    // The next batch takes the same one and makes no other.
    await find(home);
    expect(home.created).toEqual([`${NAME} (3)`]);
  });

  it("a_file_of_that_name_is_passed_over", async () => {
    const home = fakeHome({ files: [NAME] });
    await expect(find(home)).resolves.toEqual({
      folder: folder(`${NAME} (2)`),
    });
  });

  it("shared_home_waits_for_upload_anyway", async () => {
    const home = fakeHome({ shared: [ROOT] });
    await expect(find(home)).resolves.toBe("shared_home");
    expect(home.created).toEqual([]);
    await expect(find(home, true)).resolves.toEqual({ folder: folder(NAME) });
  });

  it("refused_check_sends_nothing", async () => {
    const home = fakeHome({ refused: true });
    await expect(find(home, true)).rejects.toBeInstanceOf(ProblemError);
    expect(home.created).toEqual([]);
  });

  it("no_home_space_is_said", async () => {
    await expect(find(fakeHome({ home: false }))).resolves.toBe("no_home");
  });
});
