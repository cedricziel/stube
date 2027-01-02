import { ProblemError } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, screen, within } from "@testing-library/dom";
import { render, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { loadProblemWords } from "../../../../../web/packages/ui/src/texts/problems.ts";
import { clientProblem, pathId, toProblem } from "../src/api.ts";
import App from "../src/App.svelte";
import { mount as mountWindow } from "../src/index.ts";
import CopyLink from "../src/CopyLink.svelte";
import Details from "../src/Details.svelte";
import { Formats, sortItems } from "../src/format.ts";
import Items from "../src/Items.svelte";
import LinkView from "../src/LinkView.svelte";
import MoveDialog from "../src/MoveDialog.svelte";
import { cannotAdd, failureSentence, refOf } from "../src/moves.ts";
import NameDialog from "../src/NameDialog.svelte";
import NoteEditor from "../src/NoteEditor.svelte";
import { Coming } from "../src/notes/adding.svelte.ts";
import { bills as duBills } from "../src/texts/bills-de.ts";
import { bills as formalBills } from "../src/texts/bills-de-formal.ts";
import { dialogs as duDialogs } from "../src/texts/dialogs-de.ts";
import { dialogs as formalDialogs } from "../src/texts/dialogs-de-formal.ts";
import { editor as duEditor } from "../src/texts/editor-de.ts";
import { editor as formalEditor } from "../src/texts/editor-de-formal.ts";
import { exporting as duExporting } from "../src/texts/export-de.ts";
import { exporting as formalExporting } from "../src/texts/export-de-formal.ts";
import { files as duFiles } from "../src/texts/files-de.ts";
import { files as formalFiles } from "../src/texts/files-de-formal.ts";
import { frame as duFrame } from "../src/texts/frame-de.ts";
import { frame as formalFrame } from "../src/texts/frame-de-formal.ts";
import { handed as duHanded } from "../src/texts/handed-de.ts";
import { handed as formalHanded } from "../src/texts/handed-de-formal.ts";
import { importing as duImporting } from "../src/texts/import-de.ts";
import { importing as formalImporting } from "../src/texts/import-de-formal.ts";
import { letters as duLetters } from "../src/texts/letters-de.ts";
import { letters as formalLetters } from "../src/texts/letters-de-formal.ts";
import { mounts as duMounts } from "../src/texts/mounts-de.ts";
import { mounts as formalMounts } from "../src/texts/mounts-de-formal.ts";
import { note as du } from "../src/texts/note-de.ts";
import { note as formal } from "../src/texts/note-de-formal.ts";
import { window as duWindow } from "../src/texts/notes-de.ts";
import { window as formalWindow } from "../src/texts/notes-de-formal.ts";
import { loadTexts } from "../src/texts/index.ts";
import { paper as duPaper } from "../src/texts/paper-de.ts";
import { paper as formalPaper } from "../src/texts/paper-de-formal.ts";
import { paperwork as duPaperwork } from "../src/texts/paperwork-de.ts";
import { paperwork as formalPaperwork } from "../src/texts/paperwork-de-formal.ts";
import { requests as duRequests } from "../src/texts/requests-de.ts";
import { requests as formalRequests } from "../src/texts/requests-de-formal.ts";
import { sync as duSync } from "../src/texts/sync-de.ts";
import { sync as formalSync } from "../src/texts/sync-de-formal.ts";
import { trash as duTrash } from "../src/texts/trash-de.ts";
import { trash as formalTrash } from "../src/texts/trash-de-formal.ts";
import { versions as duVersions } from "../src/texts/versions-de.ts";
import { versions as formalVersions } from "../src/texts/versions-de-formal.ts";
import { viewer as duViewer } from "../src/texts/viewer-de.ts";
import { viewer as formalViewer } from "../src/texts/viewer-de-formal.ts";
import { UploadQueue } from "../src/upload.ts";
import AddPaperwork from "../src/AddPaperwork.svelte";
import Paperwork from "../src/Paperwork.svelte";
import { Overtaken, refusal } from "../src/paperwork.ts";
import Requests from "../src/Requests.svelte";
import SearchPane from "../src/SearchPane.svelte";
import SaveToFiles from "../src/SaveToFiles.svelte";
import SharedCell from "../src/SharedCell.svelte";
import Sidebar from "../src/Sidebar.svelte";
import SyncReport from "../src/SyncReport.svelte";
import { placeLink } from "../src/places.ts";
import { restoreErrorMessage, restoredMessage } from "../src/trash-restore.ts";
import Viewer from "../src/Viewer.svelte";
import ComingLine from "../src/write/ComingLine.svelte";
import Writer from "../src/write/Writer.svelte";
import { saveCopy } from "../src/note-save.ts";
import Rescue from "../src/notes/Rescue.svelte";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";
import { BOOK, filled, openNotesIn } from "./notes-server.ts";
import TextsWindow from "./TextsWindow.svelte";
import { fakeServer, fileOf } from "./upload-server.ts";
import WithTexts from "./WithTexts.svelte";

const GARDEN = fileId(11);
const windows: (() => unknown)[] = [];
/** Opens a window as the desktop does, in the language of the person. */
async function open(
  locale: string,
  path = "/",
  server = filled(),
  module: "notes" | "files" = "notes",
) {
  const opened = await openNotesIn(locale, server, path, module);
  windows.push(opened.unmount, () => {
    opened.el.remove();
  });
  return opened;
}
afterEach(async () => {
  for (const close of windows.splice(0)) await close();
  await loadTexts("en");
  vi.unstubAllGlobals();
});
const FORMAL = {
  note: formal,
  notes: formalWindow,
  versions: formalVersions,
  bills: formalBills,
  dialogs: formalDialogs,
  editor: formalEditor,
  exporting: formalExporting,
  files: formalFiles,
  frame: formalFrame,
  handed: formalHanded,
  importing: formalImporting,
  letters: formalLetters,
  mounts: formalMounts,
  paper: formalPaper,
  paperwork: formalPaperwork,
  requests: formalRequests,
  sync: formalSync,
  trash: formalTrash,
  viewer: formalViewer,
};

it("opens_notes_in_german", async () => {
  const { el, ui } = await open("de");
  await ui.findByText("Nur du kannst dieses Notizbuch sehen");
  expect(el.lang).toBe("de");
  ui.getByRole("navigation", { name: "Notizbuch" });
  await ui.findByRole("tree", { name: "Notizen in „Notes“" });
  await ui.findByText("Wähle eine Notiz");
  for (const name of ["Notiz öffnen", "Heute", "Neue Notiz"])
    ui.getByRole("button", { name });
  expect(await axeViolations(el)).toEqual([]);
});

it("notes_speak_with_sie", async () => {
  const { ui } = await open("de-x-formal");
  await ui.findByText("Nur Sie können dieses Notizbuch sehen");
  await ui.findByText("Wählen Sie eine Notiz");
});

it("opens_files_in_german", async () => {
  const el = document.createElement("div");
  document.body.append(el);
  const handle = await mountWindow(
    el,
    filesContext({
      session: { locale: "de" },
      route: `/folder/${HOME}`,
      api: { ...SPACES, ...folder(node(HOME, ""), []) },
    }),
  );
  windows.push(
    () => handle.unmount(),
    () => {
      el.remove();
    },
  );
  const ui = within(el);
  await ui.findByRole("navigation", { name: "Orte" });
  expect(el.lang).toBe("de");
  await ui.findAllByText("Eigene Dateien");
  expect(ui.queryByText("Home")).toBeNull();
  await ui.findByRole("button", { name: "Neuer Ordner" });
  expect(await axeViolations(el)).toEqual([]);
});

it("a_guest_of_a_whole_space_reads_geteilte_dateien", async () => {
  const el = document.createElement("div");
  document.body.append(el);
  const space = node(HOME, "Home", { parent: null, whole_space: true });
  const ctx = filesContext({
    session: { kind: "link", locale: "de" },
    intent: { kind: "open", objects: [{ id: space.id, type: "files/folder" }] },
    api: folder(space, []),
  });
  const handle = await mountWindow(el, ctx);
  windows.push(
    () => handle.unmount(),
    () => {
      el.remove();
    },
  );
  await within(el).findAllByText("Geteilte Dateien");
  expect(ctx.calls.window).toContainEqual(["setTitle", "Geteilte Dateien"]);
  expect(el.textContent).not.toContain("Home");
});

it("a_note_without_an_answer_is_told_in_german", async () => {
  const server = filled();
  const { api } = server;
  server.api = {
    ...api,
    fetch: (path, init) =>
      path.endsWith("/content")
        ? Promise.reject(new TypeError("Failed to fetch"))
        : api.fetch(path, init),
  };
  const { ui } = await open("de", `/book/${BOOK}/note/${GARDEN}`, server);
  await ui.findByText("Die Notizen konnten nicht geladen werden");
});

it("a_file_without_an_answer_is_told_in_german", async () => {
  const server = filled();
  server.api = {
    ...server.api,
    fetch: () => Promise.reject(new TypeError("Failed to fetch")),
  };
  const { ui } = await open("de-x-formal", `/file/${GARDEN}`, server, "files");
  await ui.findByText("Die Dateien konnten nicht geladen werden");
  ui.getByText("Prüfen Sie die Verbindung und versuchen Sie es noch einmal.");
});

it("a_file_the_server_refuses_is_told_in_german", async () => {
  const missing = `/file/${fileId(99)}`;
  const { ui } = await open("de", missing, filled(), "files");
  await ui.findByText("Das wurde nicht gefunden");
  expect(ui.queryByText("Not found")).toBeNull();
});

it("words_what_the_server_says_and_keeps_what_files_says", async () => {
  await loadProblemWords("de-x-formal");
  const offline = { title: "Offline", detail: "Kein Netz" };
  const refused = (type: string): ProblemError =>
    new ProblemError(
      { type, title: "Refused", detail: "Too late." },
      new Response(null, { status: 409 }),
    );
  expect(
    toProblem(refused("urn:stube:problem:forbidden"), offline),
  ).toMatchObject({
    type: "urn:stube:problem:forbidden",
    status: 409,
    title: "Das dürfen Sie nicht",
    detail: "Der Server meldet: „Too late.“",
  });
  expect(toProblem(new TypeError("no"), offline)).toMatchObject(offline);
  const own = clientProblem("Kein eigener Ordner", "Bitte neu anmelden.");
  expect(toProblem(own, offline)).toBe(own);
  await loadProblemWords("en");
});

it("a_note_that_was_deleted_is_told_in_german", async () => {
  const { ui } = await open("de", `/book/${BOOK}/note/${GARDEN}`);
  fireEvent.click(
    await ui.findByRole("menuitem", { name: "Löschen", hidden: true }),
  );
  await ui.findByText("„Garden“ ist im Papierkorb.");
  ui.getByRole("button", { name: "Rückgängig" });
});

it("the_own_space_has_a_german_name", async () => {
  const { ui } = await open("de");
  fireEvent.click(
    await ui.findByRole("menuitem", {
      name: "Ordner als Notizbuch verwenden …",
      hidden: true,
    }),
  );
  // The folder is open, and not only offered.
  await ui.findByText("Hier sind keine Ordner.");
  ui.getByText("Eigene Dateien");
  expect(ui.queryByText("Home")).toBeNull();
});

it("a_lost_connection_is_told_in_german", async () => {
  const server = filled();
  server.api = {
    ...server.api,
    fetch: () => Promise.reject(new TypeError("Failed to fetch")),
  };
  const { ui } = await open("de-x-formal", "/", server);
  await ui.findByText("Die Notizen konnten nicht geladen werden");
  ui.getByText("Prüfen Sie die Verbindung und versuchen Sie es noch einmal.");
});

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

const FORMATS = new Formats("de", "UTC");
const show = (shows: unknown, given: Record<string, unknown>) =>
  render(WithTexts, { texts: FORMAL, shows, given } as never);

it("lists_files_in_german", async () => {
  const { container } = show(Items, {
    items: [
      node(folderId(3), "Fotos", {
        kind: "folder",
        child_count: { shown: 1 },
      }),
      node(fileId(4), "Rechnung.pdf", { media_type: "application/pdf" }),
    ],
    label: "Eigene Dateien",
    view: "list",
    sort: "name",
    descending: false,
    onsort: () => undefined,
    onopen: () => undefined,
    formats: FORMATS,
  });
  screen.getByRole("button", { name: "Nach „Geändert“ sortieren" });
  expect(container.textContent).toContain("Geändert");
  expect(await axeViolations(container)).toEqual([]);
  expect(
    sortItems("size", true, () => undefined, formalFiles.sorts).map(
      ({ label }) => label,
    ),
  ).toEqual([
    "Nach Namen sortieren",
    "Nach Änderungsdatum sortieren",
    "Nach Größe sortieren (größte zuerst)",
  ]);
});

it("opens_a_folder_of_the_files_window_in_german", async () => {
  // The server calls the root of a person's own space "Home".
  const home = node(HOME, "Home");
  const rent = node(fileId(5), "Miete.pdf");
  const { container } = show(App, {
    ctx: filesContext({ api: { ...SPACES, ...folder(home, [rent]) } }),
  });
  await screen.findByText("1 Objekt");
  screen.getByRole("listbox", { name: "Eigene Dateien" });
  for (const name of ["Neuer Ordner", "Neue Notiz", "Hochladen", "Details"])
    screen.getByRole("button", { name });
  expect(await axeViolations(container)).toEqual([]);

  // F6 finds the parts of the window whatever they are called.
  const places = screen.getByRole("navigation", { name: "Orte" });
  const list = screen.getByRole("listbox");
  list.focus();
  fireEvent.keyDown(list, { key: "F6", shiftKey: true });
  if (!places.contains(document.activeElement))
    fireEvent.keyDown(document.activeElement ?? list, {
      key: "F6",
      shiftKey: true,
    });
  expect(places.contains(document.activeElement)).toBe(true);
});

it("names_the_space_of_somebody_else_in_german", async () => {
  const theirs = node(folderId(8), "Home", { parent: null });
  const found = {
    id: theirs.id,
    shared_space: { owner_name: "Robin", folders: [], itself: true },
  };
  const ctx = filesContext({
    route: `/folder/${theirs.id}`,
    api: {
      ...SPACES,
      ...folder(theirs, []),
      "POST /api/v1/objects/resolve": { items: [found], not_found: [] },
    },
  });
  show(App, { ctx });
  await waitFor(() => {
    expect(ctx.calls.window).toContainEqual(["setTitle", "Dateien von Robin"]);
  });
  expect(duFiles.places.filesOf()).toBe("Geteilte Dateien");
});

it("says_in_german_where_items_went", () => {
  expect(formalFrame.moved("Miete.pdf", 1, "Verträge")).toBe(
    "„Miete.pdf“ wurde nach „Verträge“ verschoben.",
  );
  expect(formalFrame.trashed(undefined, 3)).toBe(
    "3 Objekte sind im Papierkorb.",
  );
  expect(formalFrame.cut("Miete.pdf", 1)).toBe(
    "„Miete.pdf“ ist ausgeschnitten. Öffnen Sie einen Ordner und fügen Sie das Objekt dort ein.",
  );
});

it("moves_items_in_german", async () => {
  const from = node(folderId(3), "Verträge");
  const rent = node(fileId(5), "Miete.pdf");
  show(MoveDialog, {
    open: true,
    api: filesContext({ api: { ...SPACES, ...folder(from, [rent]) } }).api,
    signal: new AbortController().signal,
    items: [rent],
    from,
    trail: [from],
    spaces: [],
    labelOf: ({ name }: { name: string }) => name,
    showHidden: false,
    onmoved: () => undefined,
  });
  const dialog = await screen.findByRole("dialog", { name: "Verschieben" });
  within(dialog).getByText("„Miete.pdf“ aus „Verträge“");
  within(dialog).getByRole("button", { name: "Hierher verschieben" });
  await within(dialog).findByText("Liegt schon in diesem Ordner.");

  const lost = [{ item: refOf(rent), error: new TypeError() }];
  expect(failureSentence(lost, "moved", formalFrame)).toBe(
    "„Miete.pdf“ konnte nicht verschoben werden. Die Verbindung ist abgebrochen.",
  );
  expect(cannotAdd(from, "Verträge", formalFrame.refused, false)).toBe(
    "Sie dürfen zu „Verträge“ keine Dateien hinzufügen.",
  );
});

it("shows_the_details_of_an_item_in_german", async () => {
  const rent = node(fileId(5), "Miete.pdf");
  const { container } = show(Details, {
    node: rent,
    label: "Miete.pdf",
    formats: FORMATS,
    loadActivity: () =>
      Promise.resolve([
        {
          type: "Delete",
          actor: { id: "anna", name: "Anna" },
          object: { id: rent.id, name: "Miete.pdf" },
          published: "2027-01-04T10:00:00Z",
        },
      ]),
    onclose: () => undefined,
  });
  await screen.findByText("Anna hat das in den Papierkorb gelegt");
  const details = within(
    screen.getByRole("complementary", { name: "Details" }),
  );
  for (const term of ["Art", "Geändert"]) details.getByText(term);
  details.getByRole("button", { name: "Details schließen" });
  expect(await axeViolations(container)).toEqual([]);

  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: () => Promise.reject(new Error("denied")) },
  });
  show(CopyLink, { ctx: filesContext({}), node: rent, label: "Miete.pdf" });
  fireEvent.click(screen.getByRole("button", { name: "Link kopieren" }));
  await screen.findByText(
    "Der Link konnte nicht kopiert werden. Markieren Sie ihn und kopieren Sie ihn selbst.",
  );
  screen.getByLabelText("Link zu „Miete.pdf“");
});

it("says_in_german_who_else_sees_an_item", () => {
  const { sharing } = formalFrame;
  show(SharedCell, {
    sharing: {
      people: [
        { id: "house", name: sharing.household[1], household: true, reach: 1 },
        { id: "anna", name: "Anna", household: false, reach: 0 },
      ],
      link: true,
    },
  });
  screen.getByText("Geteilt mit: Alle im Haushalt außer Gästen und Anna");
  screen.getByText("Alle mit dem Link");
  expect(sharing.folder("Anna", 2, false)).toBe(
    "Alles hier ist mit Anna und 2 weiteren Personen geteilt",
  );
  expect(sharing.folder(2, 0, true)).toBe(
    "Außerdem mit allen im Haushalt, auch Gästen, geteilt",
  );
});

it("restores_from_the_trash_in_german", async () => {
  const gone = {
    ...node(fileId(5), "Miete.pdf"),
    parent: folderId(3),
    original_path: "Verträge/",
    trashed_at: "2027-01-02T09:00:00Z",
    trashed_by: null,
    purge_at: "2027-02-01T09:00:00Z",
  };
  const ctx = filesContext({
    route: "/trash/sp_family",
    api: {
      ...SPACES,
      "GET /api/files/v1/spaces/sp_family/trash?limit=200": {
        items: [gone],
        next_cursor: null,
      },
      "POST /api/v1/authz/check": { allowed: true },
      [`POST /api/files/v1/trash/${pathId(gone.id)}/restore`]: gone,
    },
  });
  show(App, { ctx });
  fireEvent.click(await screen.findByText("Miete.pdf"));
  const bar = within(
    await screen.findByRole("toolbar", { name: "Auswahl im Papierkorb" }),
  );
  bar.getByText("1 ausgewählt");
  fireEvent.click(bar.getByRole("button", { name: "Wiederherstellen" }));
  await vi.waitFor(() => {
    expect(ctx.calls.toast.map(({ message }) => message)).toEqual([
      "„Miete.pdf“ wurde im vorherigen Ordner wiederhergestellt.",
    ]);
  });
});

it("the_trash_names_the_own_space_in_german", async () => {
  const gone = (n: number, name: string, path: string, above: string[]) => ({
    ...node(fileId(n), name),
    parent: above.at(-1) ?? null,
    original_path: path,
    original_ancestor_ids: above,
    trashed_at: "2027-01-02T09:00:00Z",
    trashed_by: null,
    purge_at: "2027-02-01T09:00:00Z",
  });
  const ctx = filesContext({
    route: "/trash/sp_home",
    api: {
      ...SPACES,
      "GET /api/files/v1/spaces/sp_home/trash?limit=200": {
        items: [
          gone(5, "Miete.pdf", "Home/", [HOME]),
          gone(6, "Strom.pdf", "Home/Home/", [HOME, folderId(3)]),
          // A shared folder or space that is called so.
          gone(8, "Plan.pdf", "Home/", [folderId(4)]),
        ],
        next_cursor: null,
      },
    },
  });
  show(App, { ctx });
  const pathOf = async (name: string) =>
    (await screen.findByText(name)).nextElementSibling?.textContent;
  await vi.waitFor(async () => {
    expect(await pathOf("Miete.pdf")).toBe("Eigene Dateien/");
  });
  expect(await pathOf("Strom.pdf")).toBe("Eigene Dateien/Home/");
  expect(await pathOf("Plan.pdf")).toBe("Home/");
});

it("tells_in_german_what_was_not_restored", () => {
  const entry = (name: string) =>
    ({ id: name, name, parent: "a", detail: "" }) as never;
  expect(
    restoredMessage(
      [{ entry: entry("Miete.pdf"), name: "Miete 2.pdf", parent: "root" }],
      formalTrash,
    ),
  ).toBe(
    "„Miete.pdf“ wurde als „Miete 2.pdf“ im Hauptordner statt im vorherigen Ordner wiederhergestellt.",
  );
  expect(
    restoreErrorMessage(
      [{ entry: entry("Alt.pdf"), error: null }],
      [{ entry: entry("Neu.pdf"), error: new TypeError() }],
      [{ entry: entry("Bild.png") }],
      formalTrash,
    ),
  ).toBe(
    "„Alt.pdf“ ist nicht mehr im Papierkorb. „Neu.pdf“ konnte nicht wiederhergestellt werden. Prüfen Sie die Verbindung und versuchen Sie es noch einmal. „Bild.png“ wurde nicht wiederhergestellt, weil der übergeordnete Ordner nicht wiederhergestellt werden konnte.",
  );

  // A very long name is shortened, and the end of the sentence stays.
  const long = restoredMessage(
    [{ entry: entry("x".repeat(600)), name: "x".repeat(600), parent: "a" }],
    formalTrash,
  );
  expect(long).toHaveLength(500);
  expect(long).toMatch(/…“ wurde im vorherigen Ordner wiederhergestellt\.$/);
});

it("saves_shared_files_in_german", async () => {
  const home = node(HOME, "Home");
  const ctx = filesContext({
    route: "/save",
    intent: {
      kind: "share",
      files: [new File(["x"], "Miete.pdf")],
      uploads: [{ name: "" }],
    } as never,
    api: {
      ...SPACES,
      ...folder(home, []),
      "POST /api/v1/authz/check": { allowed: false },
    },
  });
  const { container } = show(SaveToFiles, { ctx });
  screen.getByRole("heading", { name: "In „Dateien“ speichern" });
  screen.getByText("1 Datei: Miete.pdf");
  screen.getByText(
    "1 geteilte Datei konnte nicht gelesen werden. Teilen Sie sie in der anderen App noch einmal mit der App „Dateien“.",
  );
  await screen.findByText(
    "Sie dürfen zu „Eigene Dateien“ keine Dateien hinzufügen.",
  );
  screen.getByRole("button", { name: "Hier speichern" });
  expect(await axeViolations(container)).toEqual([]);
});

it("opens_a_shared_link_in_german", async () => {
  const trip = node(folderId(20), "Reise");
  const disk = node(folderId(21), "Platte", { origin: "external" });
  const ctx = filesContext({
    session: { kind: "link" },
    api: { ...folder(trip, [disk]) },
  });
  show(LinkView, { ctx, root: trip.id, id: trip.id });
  await screen.findByText(
    "Einige Dateien lassen sich über diesen Link nicht herunterladen und fehlen im ZIP.",
  );
  screen.getByRole("button", { name: "Herunterladen" });
  screen.getByRole("button", { name: "Als Raster anzeigen" });
});

it("opens_a_file_in_german", async () => {
  const film = node(fileId(30), "Urlaub.xyz");
  const { container } = show(Viewer, {
    ctx: filesContext({
      api: { [`GET /api/files/v1/nodes/${pathId(film.id)}`]: film },
    }),
    id: film.id,
    onclose: () => undefined,
  });
  await screen.findByText(
    "Diese Datei lässt sich hier nicht anzeigen. Laden Sie sie herunter, um sie zu öffnen.",
  );
  screen.getByRole("button", { name: "Vorschau schließen" });
  screen.getByRole("button", { name: "Herunterladen" });
  expect(await axeViolations(container)).toEqual([]);
});

it("shows_a_document_and_a_table_in_german", async () => {
  const letter = node(fileId(31), "Brief.docx", {
    media_type:
      "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  });
  const costs = node(fileId(32), "Kosten.csv", { media_type: "text/csv" });
  const api = {
    [`GET /api/files/v1/nodes/${pathId(letter.id)}`]: letter,
    [`GET /api/files/v1/files/${pathId(letter.id)}/text`]: {
      blocks: [{ kind: "paragraph", text: "Hallo Anna" }],
      truncated: true,
    },
    [`GET /api/files/v1/nodes/${pathId(costs.id)}`]: costs,
    [`GET /api/files/v1/files/${pathId(costs.id)}/content?disposition=inline`]:
      () => new Response("Posten;Betrag\nMiete;950\n"),
  };
  const first = show(Viewer, { ctx: filesContext({ api }), id: letter.id });
  await screen.findByText(
    /^Hier steht nur der Text\. Laden Sie die Datei herunter/,
  );
  screen.getByText(
    "Die Datei ist zu lang, um sie ganz anzuzeigen. Hier steht nur ihr Anfang.",
  );
  first.unmount();

  show(Viewer, { ctx: filesContext({ api }), id: costs.id });
  await screen.findByRole("table", { name: "Kosten.csv" });
  fireEvent.click(screen.getByRole("button", { name: "Quelltext" }));
  screen.getByRole("button", { name: "Tabelle" });
});

it("writes_a_new_note_in_german", async () => {
  const { container } = show(NoteEditor, {
    open: true,
    ctx: filesContext({}),
    created: "Reise.md",
    parent: folderId(3),
    label: "Verträge",
    uploadSource: Symbol("window"),
    discard: () => undefined,
  });
  const dialog = within(
    await screen.findByRole("dialog", { name: "Reise.md" }),
  );
  dialog.getByRole("textbox", { name: "Text von „Reise.md“" });
  expect(container.textContent).toContain(
    "Die Notiz wird in „Verträge“ gespeichert, wenn Sie „Notiz erstellen“ wählen.",
  );
  dialog.getByRole("button", { name: "Notiz erstellen" });
  dialog.getByLabelText("Karte oder Foto");

  fireEvent.click(dialog.getByRole("button", { name: "Entwurf verwerfen" }));
  dialog.getByText(
    "Diesen Entwurf verwerfen? Dateien, die schon im Ordner liegen, bleiben unverändert.",
  );
  dialog.getByRole("button", { name: "Weiter bearbeiten" });
  expect(await axeViolations(container)).toEqual([]);
});

it("adds_a_letter_in_german", async () => {
  const home = node(HOME, "Home");
  const { container } = show(AddPaperwork, {
    ctx: filesContext({
      session: { locale: "de-x-formal" },
      api: {
        ...SPACES,
        ...folder(home, []),
        "POST /api/v1/authz/check": { allowed: true },
      },
    }),
    readSpaces: () =>
      Promise.resolve([
        { id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" },
      ]),
    labelOf: ({ id, name }: { id: string; name: string }) =>
      id === HOME ? "Eigene Dateien" : name,
    showHidden: false,
    uploadSource: Symbol("window"),
    onfolder: () => undefined,
    onclose: () => undefined,
  });
  const dialog = within(
    await screen.findByRole("dialog", { name: "Unterlagen hinzufügen" }),
  );
  await dialog.findByText("Eigene Dateien / Paperwork");
  dialog.getByRole("button", { name: "Fotos oder PDF wählen" });
  expect(dialog.getByLabelText<HTMLInputElement>("Name").value).toMatch(
    /^Brief \d{4}-\d\d-\d\d\.pdf$/,
  );
  const amount = dialog.getByLabelText("Betrag");
  fireEvent.input(amount, { target: { value: "viel" } });
  fireEvent.blur(amount);
  await dialog.findByText(
    /^Geben Sie einen Betrag ein, zum Beispiel 84,20\s€\.$/,
  );
  dialog.getByRole("button", { name: "Brief hinzufügen" });
  dialog.getByText(/^Optional\. /);
  expect(formalPaperwork.letter.notMade("Paperwork", null)).toBe(
    "Der Ordner „Paperwork“ konnte nicht erstellt werden. Die Verbindung ist abgebrochen.",
  );
  expect(await axeViolations(container)).toEqual([]);
});

it("notes_sender_date_and_amount_in_german", async () => {
  const bill = {
    supplier: "Stadtwerke",
    document_date: "2026-11-03",
    amount_minor: 8420,
    currency: "EUR",
  };
  const file = {
    paperwork: bill,
    etag: '"1"',
    can_edit: true,
    suggested: null,
  };
  show(Paperwork, {
    ctx: filesContext({
      session: { locale: "de" },
      api: {
        [`GET /api/files/v1/nodes/${pathId(fileId(40))}/paperwork`]: file,
      },
    }),
    id: fileId(40),
    version: 1,
    onchange: () => undefined,
  });
  await screen.findByRole("heading", { name: "Unterlagen" });
  screen.getByText("Datum des Briefs");
  screen.getByText("03.11.2026");
  fireEvent.click(screen.getByRole("button", { name: "Ändern" }));
  await screen.findByRole("button", { name: "Aus den Unterlagen entfernen" });

  const refused = (error: unknown) =>
    refusal(error, "de", formalPaperwork.refused);
  expect(refused(new Overtaken(file as never))).toMatch(
    /^Jemand anderes hat das inzwischen geändert\. Jetzt steht dort: Stadtwerke, 03\.11\.2026, 84,20\s€\. Speichern Sie noch einmal, um es durch Ihre Angaben zu ersetzen\.$/,
  );
  expect(refused(new Overtaken({ ...file, paperwork: null }))).toContain(
    "Jetzt steht dort nichts.",
  );
  expect(refused(new TypeError())).toBe(
    "Stube hat das Speichern nicht bestätigt. Versuchen Sie es noch einmal.",
  );
});

it("tells_in_german_which_macs_sync_a_folder", async () => {
  const id = folderId(42);
  const path = `/api/files/v1/folders/${pathId(id)}`;
  const mac = "0190aa00-0000-7000-8000-000000abc123";
  const headers = { Date: "Fri, 01 Jan 2021 10:05:00 GMT" };
  const received_at = "2021-01-01T10:00:00Z";
  const { container } = show(SyncReport, {
    ctx: filesContext({
      session: { locale: "de-x-formal" },
      api: {
        [`GET ${path}/sync-report`]: () =>
          Response.json(
            { state: "pending", received_at, stale: true },
            { headers },
          ),
        [`GET ${path}/sync-pairings`]: () =>
          Response.json(
            {
              items: [
                {
                  pairing_id: mac,
                  label: "home",
                  received_at,
                  state: "reported",
                  stale: true,
                },
              ],
            },
            { headers },
          ),
        [`POST ${path}/sync-pairings/${mac}/stop`]: () =>
          problem(403, "urn:stube:problem:forbidden"),
      },
    }),
    id,
    label: "Reise",
    formats: FORMATS,
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Synchronisierung prüfen" }),
  );
  await screen.findByText(
    /^Veraltet\. Der Computer meldet ausstehende Änderungen\. Empfangen: 01\.01\.2021/,
  );
  const list = within(
    await screen.findByRole("list", { name: "Macs für diesen Ordner" }),
  );
  list.getByText("Mac zu Hause · ABC123");
  list.getByText("Zurzeit kein Kontakt. Letzter Kontakt vor 5 Minuten.");
  expect(await axeViolations(container)).toEqual([]);
  fireEvent.click(
    list.getByRole("button", {
      name: "Synchronisierung beenden: „Mac zu Hause · ABC123“",
    }),
  );
  const asked = within(
    await screen.findByRole("dialog", {
      name: "Synchronisierung auf „Mac zu Hause · ABC123“ beenden?",
    }),
  );
  asked.getByText(/^Nur dieser Mac wird gebeten, „Reise“ nicht mehr/);
  fireEvent.click(
    asked.getByRole("button", { name: "Synchronisierung beenden" }),
  );
  await screen.findByText(
    "Der Server hat die Anfrage an „Mac zu Hause · ABC123“ abgelehnt. Prüfen Sie den Stand, bevor Sie es noch einmal versuchen.",
  );
  expect(duSync.contact([1, "day"], false)).toBe("Letzter Kontakt vor 1 Tag.");
  expect(duSync.contact([3, "day"], false)).toBe(
    "Letzter Kontakt vor 3 Tagen.",
  );
});

it("asks_for_files_in_german", async () => {
  const link = {
    id: "lnk_0198c000-0000-7000-8000-000000000061",
    role: "uploader",
    object: { id: folderId(3), type: "files/folder", title: "Belege" },
    expires_at: "2027-01-03T12:00:00Z",
  };
  const { container } = show(Requests, {
    ctx: filesContext({
      session: { locale: "de-x-formal" },
      api: {
        "GET /api/v1/share-links?mine=true&limit=200": {
          items: [link],
          next_cursor: null,
        },
        "POST /api/v1/share-links": {
          ...link,
          id: link.id.slice(0, -1) + "2",
          url: "https://stube.test/s/#secret",
        },
        [`DELETE /api/v1/share-links/${link.id}`]: () =>
          new Response(null, { status: 204 }),
      },
    }),
    folder: folderId(3),
    label: "Belege",
    formats: FORMATS,
    onclose: () => undefined,
  });
  const dialog = within(
    await screen.findByRole("dialog", { name: "Dateianfragen" }),
  );
  await dialog.findByText(/^Gültig bis 03\.01\.2027/);
  expect(container.textContent).toContain(
    "Wer diesen Link hat, kann Dateien in den Ordner „Belege“ hochladen, dort aber nichts sehen",
  );
  expect(dialog.getByLabelText("Gültig für").textContent).toContain("7 Tage");
  expect(await axeViolations(container)).toEqual([]);
  fireEvent.click(dialog.getByRole("button", { name: "Link erstellen" }));
  await dialog.findByLabelText("Link zum Hochladen");
  dialog.getByText(/^Kopieren Sie diesen Link/);
  fireEvent.click(
    dialog.getByRole("button", {
      name: "Anfrage 00000061 für „Belege“ beenden",
    }),
  );
  await dialog.findByText(/^Die Anfrage wurde beendet\./);
  dialog.getByRole("button", { name: "Fertig" });
});

it("names_the_places_in_german", () => {
  show(Sidebar, {
    places: [
      placeLink({ key: "shared" }, formalFiles.places),
      placeLink({ key: "trash", space: "home" }, formalFiles.places),
    ],
    current: "trash",
    onopen: () => undefined,
  });
  const places = within(screen.getByRole("navigation", { name: "Orte" }));
  places.getByRole("button", { name: "Mit mir geteilt" });
  places.getByRole("button", { name: "Papierkorb", current: "page" });
});

it("says_in_german_that_nothing_was_found", () => {
  show(SearchPane, {
    search: {
      phase: "done",
      text: "Miete",
      folder: folderId(3),
      rows: [],
      more: false,
      loadingMore: false,
      moreFailed: false,
      problem: null,
      tryWholeWord: false,
    },
    formats: FORMATS,
    scope: "Verträge",
    onopen: () => undefined,
    onfolder: () => undefined,
    onup: () => undefined,
    onmore: () => undefined,
    onretry: () => undefined,
  });
  expect(screen.getByRole("status").textContent).toBe("Keine Ergebnisse");
  screen.getByText("Keine Dateien zu „Miete“ gefunden");
  screen.getByText(
    "Es wurde nur in „Verträge“ gesucht. Schalten Sie die Einschränkung aus, um alle Dateien zu durchsuchen.",
  );
});

it("gives_unsaved_text_back_in_german", async () => {
  const draft = {
    base: undefined,
    book: BOOK,
    parent: BOOK,
    name: "Garten.md",
    text: "Bohnen",
  };
  const view = (maybe?: true) => ({
    texts: FORMAL,
    shows: Rescue as never,
    given: {
      ctx: createTestContext({}),
      desk: undefined,
      text: { id: "one", draft, maybe },
      books: [{ id: BOOK, name: "Notizen", own: true, can_edit: true }],
      open: true,
      ondone: () => undefined,
    },
  });
  const first = render(WithTexts, view());
  const dialog = await screen.findByRole("dialog", {
    name: "Ihr nicht gespeicherter Text",
  });
  expect(dialog.textContent).toContain(
    "Sie können die Notiz „Garten“ nicht mehr öffnen. Dieser Text ist nur auf diesem Gerät.",
  );
  within(dialog).getByRole("button", { name: "Als neue Notiz speichern" });
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Von diesem Gerät löschen" }),
  );
  await within(dialog).findByText(
    "Diesen Text von diesem Gerät löschen? Stube hat keine andere Kopie davon.",
  );
  first.unmount();
  render(WithTexts, view(true));
  await screen.findByText(
    "Ihr Text ist vielleicht schon in „Garten“, aber Stube hat das nie bestätigt. Suchen Sie diese Notiz, bevor Sie den Text noch einmal speichern.",
  );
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
    ...space.map(save.full),
    save.copied("x", true, true),
    save.changedCopied("x", "y", true),
    save.saved("x", true),
    rename.will(1, true),
    ticks.back("x", 1),
    ticks.gone("x", 1),
  ];
  const restoring = ({ denied, unchecked, why }: typeof duTrash) => [
    denied(1, 1),
    denied(2, 2),
    unchecked(false),
    why,
  ];
  const dialog = ({ about, discard, queued }: typeof duEditor) => [
    about.creates(null),
    about.lasts(false),
    discard.sure(false),
    queued(false),
  ];
  const askable = (texts: typeof duWindow) => ({
    ...texts,
    problem: undefined,
  });
  const said = ({ move, books, problem }: typeof duWindow) => [
    problem(new TypeError()).detail,
    move.will(2, true),
    move.done("x", "y", 1, 2),
    books.readOnly(),
    books.removeAbout(true),
  ];
  const disks = ({ advice, detach, readingKept }: typeof duMounts) => [
    advice.held(1, "1"),
    advice.held(2, "2"),
    detach.failed("x", null),
    readingKept("x", null),
  ];
  /** Its sentence about the last contact needs a number and a unit. */
  const syncing = (texts: typeof duSync) => ({ ...texts, contact: undefined });
  const lists = ({ search }: typeof duFiles) => [
    search.about(null),
    search.count(0, false),
    search.count(2, true),
  ];
  const around = (texts: typeof duFrame) =>
    [1, 2].flatMap((count) => [
      texts.cut("x", count),
      texts.copy("x", count),
      texts.trashed("x", count),
      texts.moved("x", count, undefined),
    ]);
  /** Asked above with whole problems. */
  const rest = (texts: typeof du) => ({
    ...texts,
    upload: { ...texts.upload, noSpace: undefined },
    save: { ...texts.save, full: undefined },
  });
  const versioned = ({ problems, ...texts }: typeof duVersions) => [
    { ...texts, problems: { ...problems, full: undefined } },
    space.map(problems.full),
  ];
  const billed = ({ scan, ...texts }: typeof duBills) => [
    { ...texts, scan: { ...scan, full: undefined } },
    space.map(scan.full),
  ];
  const lettered = ({ letter, ...texts }: typeof duPaperwork) => [
    { ...texts, letter: { ...letter, notMadeFull: undefined } },
    space.map((problem) => letter.notMadeFull("x", problem)),
  ];
  expect(
    sayingDu([
      rest(du),
      long(du),
      versioned(duVersions),
      billed(duBills),
      duDialogs,
      duExporting,
      duFiles,
      lists(duFiles),
      duFrame,
      around(duFrame),
      duHanded,
      duMounts,
      disks(duMounts),
      duHanded.save.again(2, "expired"),
      duEditor,
      dialog(duEditor),
      duPaper,
      lettered(duPaperwork),
      duPaperwork.letter.notNoted("x", false),
      duImporting,
      duLetters,
      duLetters.cut(200, true, false),
      duLetters.form.sureAbout("x"),
      duFrame.scans.notSaved(null),
      duRequests,
      duViewer,
      syncing(duSync),
      duTrash,
      restoring(duTrash),
      askable(duWindow),
      said(duWindow),
    ]),
  ).not.toBeNull();
  expect(
    sayingDu([
      rest(formal),
      long(formal),
      versioned(formalVersions),
      billed(formalBills),
      formalDialogs,
      formalExporting,
      formalFiles,
      lists(formalFiles),
      formalFrame,
      around(formalFrame),
      formalHanded,
      formalMounts,
      disks(formalMounts),
      formalHanded.save.again(2, "expired"),
      formalEditor,
      dialog(formalEditor),
      formalPaper,
      lettered(formalPaperwork),
      formalPaperwork.letter.notNoted("x", false),
      formalImporting,
      formalLetters,
      formalLetters.cut(200, true, false),
      formalLetters.form.sureAbout("x"),
      formalFrame.scans.notSaved(null),
      formalRequests,
      formalViewer,
      syncing(formalSync),
      formalTrash,
      restoring(formalTrash),
      askable(formalWindow),
      said(formalWindow),
    ]),
  ).toBeNull();
});
