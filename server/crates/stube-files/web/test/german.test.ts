import { ProblemError } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, screen, within } from "@testing-library/dom";
import { render } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import NameDialog from "../src/NameDialog.svelte";
import { Coming } from "../src/notes/adding.svelte.ts";
import { dialogs as duDialogs } from "../src/texts/dialogs-de.ts";
import { dialogs as formalDialogs } from "../src/texts/dialogs-de-formal.ts";
import { note as du } from "../src/texts/note-de.ts";
import { note as formal } from "../src/texts/note-de-formal.ts";
import { versions as duVersions } from "../src/texts/versions-de.ts";
import { versions as formalVersions } from "../src/texts/versions-de-formal.ts";
import { UploadQueue } from "../src/upload.ts";
import ComingLine from "../src/write/ComingLine.svelte";
import Writer from "../src/write/Writer.svelte";
import { saveCopy } from "../src/note-save.ts";
import { axeViolations } from "./axe.ts";
import { fileId, folderId, problem } from "./fixtures.ts";
import { BOOK, filled } from "./notes-server.ts";
import TextsWindow from "./TextsWindow.svelte";
import { fakeServer, fileOf } from "./upload-server.ts";
import WithTexts from "./WithTexts.svelte";

const GARDEN = fileId(11);
afterEach(() => {
  vi.unstubAllGlobals();
});
const FORMAL = {
  note: formal,
  versions: formalVersions,
  dialogs: formalDialogs,
};

it("a_note_and_its_versions_speak_the_language_of_their_window", async () => {
  const server = filled();
  const garden = server.files.get(GARDEN);
  if (!garden) throw new Error("no garden");
  garden.version = 2;
  server.earlier.set(GARDEN, [{ text: "Beans", version: 1 }]);
  const ctx = {
    ...createTestContext({ module: { id: "notes", version: "0.1.0" } }),
    api: server.api,
  };
  const { container } = render(TextsWindow, {
    texts: FORMAL,
    ctx,
    note: { ...garden, id: GARDEN, name: "Garden.md" } as never,
    source: "- [x] Milk\n- [ ] Eggs",
  });
  screen.getByRole("img", { name: "Erledigt" });
  const list = await screen.findByRole("list", { name: "Versionen" });
  fireEvent.click(
    within(list).getByRole("button", { name: /^Ansehen: Gespeichert: / }),
  );
  await screen.findByRole("region", { name: "Text dieser Version" });
  screen.getByRole("button", { name: "Wiederherstellen" });
  expect(container.ownerDocument.body.textContent).toContain(
    "Alle Versionen bleiben erhalten und brauchen Speicherplatz.",
  );
  expect(await axeViolations(container)).toEqual([]);
});

it("a_refused_save_is_told_in_the_language_of_the_window", async () => {
  const api = {
    fetch: () =>
      Promise.resolve(problem(403, "urn:stube:problem:insufficient-scope")),
  } as unknown as Parameters<typeof saveCopy>[0];
  const draft = { parent: BOOK, name: "Garten.md", text: "Bohnen" };
  const told = async (texts: typeof du) =>
    (await saveCopy(api, draft, texts)).message;
  expect(await told(du)).toContain("Dein Text ist noch hier.");
  expect(await told(formal)).toContain("Ihr Text ist noch hier.");
});

it("the_editor_speaks_the_language_of_its_window", async () => {
  // The buttons stay on the page only for a finger.
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query === "(pointer: coarse)",
    media: query,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
  const { container } = render(WithTexts, {
    texts: FORMAL,
    shows: Writer as never,
    given: {
      text: "Bohnen",
      label: "Text",
      onpictures: () => undefined,
    },
  });
  // jsdom lets nobody focus a text one can write in unless it has a `tabindex`.
  const text = screen.getByRole("textbox", { name: "Text" });
  text.tabIndex = 0;
  text.focus();
  const bar = await screen.findByRole("toolbar", { name: "Formatieren" });
  expect(
    within(bar)
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label")),
  ).toEqual([
    "Überschrift",
    "Liste",
    "Checkliste",
    "Fett",
    "Kursiv",
    "Link",
    "Bild",
  ]);
  expect(await axeViolations(container)).toEqual([]);
});

it("a_picture_that_did_not_arrive_says_so_in_german", () => {
  const coming = new Coming(new File(["x"], "Beet.png"), 0, true);
  coming.percent = 5;
  const line = { coming, onretry: () => undefined, onremove: () => undefined };
  const { container, unmount } = render(ComingLine, {
    ...line,
    texts: du.write.coming,
  });
  expect(container.textContent).toContain("Wird hochgeladen: Beet.png, 5 %");
  unmount();
  coming.error = du.upload.tooLarge;
  render(ComingLine, { ...line, texts: du.write.coming });
  screen.getByText(
    "Beet.png ist nicht in der Notiz. Die Datei ist größer, als dieser Server erlaubt.",
  );
  screen.getByRole("button", { name: "Noch einmal versuchen" });
  screen.getByRole("button", { name: "Entfernen" });
});

it("an_upload_fails_in_the_language_of_the_window_that_added_it", async () => {
  const server = fakeServer();
  server.onCreate = () =>
    problem(
      507,
      "urn:stube:problem:insufficient-storage",
      "Insufficient storage",
      {
        scope: "account",
      },
    );
  const queue = new UploadQueue({
    hash: () => Promise.resolve("ab".repeat(32)),
    retryDelay: () => 0,
    parallel: 1,
  });
  const labels: (string | undefined)[] = [];
  queue.attach({
    api: server.api,
    texts: formal.upload,
    progress: (_, state) => labels.push(state?.label),
  });
  const file = { file: fileOf("a.jpg", 5), parent: folderId(3) };
  queue.add([{ ...file, texts: formal.upload }]);
  await queue.idle();
  const full =
    "Ihr Speicherplatz ist voll. Löschen Sie Dateien endgültig oder bitten Sie einen Admin des Haushalts um mehr Platz.";
  expect(queue.items[0]?.error).toBe(full);
  expect(labels).toContain("1 Datei wird hochgeladen");
  expect(labels.at(-1)).toBe(`Das Hochladen ist angehalten: ${full}`);
});

it.each([
  ["", undefined, "Geben Sie einen Namen ein."],
  [
    "Beet",
    new TypeError("Failed to fetch"),
    "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
  ],
])("a_name_%j_is_refused_in_german", async (initial, failure, told) => {
  render(WithTexts, {
    texts: FORMAL,
    shows: NameDialog as never,
    given: {
      open: true,
      title: "Neuer Ordner",
      action: "Erstellen",
      initial,
      submit: () => Promise.reject(failure ?? new Error("not asked")),
    },
  });
  fireEvent.click(await screen.findByRole("button", { name: "Erstellen" }));
  await screen.findByText(told);
  screen.getByRole("button", { name: "Abbrechen" });
});

it("the_formal_texts_never_say_du", () => {
  /** Said only with these values. */
  const space = ["account", "household", "instance", ""].map(
    (scope) =>
      new ProblemError(
        { type: "about:blank", title: "Full", scope },
        new Response(null, { status: 507 }),
      ),
  );
  const long = ({ save, rename, ticks, upload }: typeof du) => [
    ...space.map(upload.noSpace),
    save.copied("x", true, true),
    save.changedCopied("x", "y", true),
    save.saved("x", true),
    rename.will(1, true),
    ticks.back("x", 1),
    ticks.gone("x", 1),
  ];
  /** Asked above with whole problems. */
  const rest = (texts: typeof du) => ({
    ...texts,
    upload: { ...texts.upload, noSpace: undefined },
  });
  expect(sayingDu([rest(du), long(du), duVersions, duDialogs])).not.toBeNull();
  expect(
    sayingDu([rest(formal), long(formal), formalVersions, formalDialogs]),
  ).toBeNull();
});
