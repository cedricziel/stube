import { fireEvent, render, screen } from "@testing-library/svelte";
import { ProblemError } from "@stube/sdk";
import { INSUFFICIENT_STORAGE, noSpaceMessage } from "@stube/upload";
import { afterEach, describe, expect, it, vi } from "vitest";
import Uploads from "../src/Uploads.svelte";
import { NOTES, sayUpload } from "../src/upload-notes.ts";
import { uploads } from "../src/uploads.ts";
import { de } from "../src/texts/de.ts";
import { PHOTOS_TEXTS } from "../src/texts/index.ts";
import { uploadDe, uploadDeFormal } from "../src/texts/upload-de.ts";
import { uploadEn } from "../src/texts/upload-en.ts";
import { ROOT } from "./upload-fake.ts";
import { fakeServer } from "./upload-server.ts";

const photo = (name = "a.jpg"): File =>
  new File(["abc"], name, { type: "image/jpeg", lastModified: 0 });

const full = (scope: string): string =>
  noSpaceMessage(
    new ProblemError(
      { type: INSUFFICIENT_STORAGE, title: "Full", status: 507, scope },
      new Response(null, { status: 507 }),
    ),
  );

afterEach(async () => {
  uploads.cancelHeld();
  await uploads.idle();
  uploads.clear();
});

describe("Uploading in German", () => {
  it("says_every_upload_note_in_german", () => {
    const notes = [
      ...Object.values(NOTES),
      full("account"),
      full("household"),
      full("instance"),
      full("other"),
    ];
    for (const note of notes)
      for (const words of [uploadDe, uploadDeFormal])
        expect(sayUpload(note, words), note).not.toBe(note);
  });

  it("leaves_english_and_what_the_server_said_as_they_are", () => {
    expect(sayUpload(NOTES.empty, uploadEn)).toBe(NOTES.empty);
    expect(sayUpload("Some refusal of the server", uploadDe)).toBe(
      "Some refusal of the server",
    );
  });

  it("asks_about_a_shared_space_and_tells_the_shell_in_german", async () => {
    const server = fakeServer({ shared: [ROOT] });
    const progress = vi.fn();
    uploads.attach({ api: server.api, progress, words: uploadDe });
    uploads.usePageHome(ROOT);
    render(Uploads, { context: new Map([[PHOTOS_TEXTS, de]]) });

    uploads.add([photo(), new File([], "leer.jpg", { type: "image/jpeg" })]);

    expect(
      await screen.findByRole("button", { name: "Trotzdem hochladen" }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Uploads abbrechen" }),
    ).toBeTruthy();
    expect(
      screen.getByText(/Andere können deinen eigenen Bereich sehen/),
    ).toBeTruthy();
    expect(
      await screen.findByText("Wartet auf deine Entscheidung"),
    ).toBeTruthy();
    expect(screen.getByText("Diese Datei ist leer")).toBeTruthy();

    await fireEvent.click(
      screen.getByRole("button", { name: "Trotzdem hochladen" }),
    );
    await uploads.idle();
    expect(progress).toHaveBeenCalledWith(
      "photos-upload",
      expect.objectContaining({ label: "1 Foto wird hochgeladen" }),
    );
  });
});
