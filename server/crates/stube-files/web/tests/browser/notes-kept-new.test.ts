/** Notes with the browser's real storage: a new note whose creation was not confirmed. */
import { fireEvent, within } from "@testing-library/dom";
import { forget, unsaved } from "@stube/kept";
import { userEvent } from "vitest/browser";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Kept } from "../../src/notes/kept.ts";
import { fileId, problem } from "../../test/fixtures.ts";
import {
  BOOK,
  filled,
  type NotesServer,
  openNotes,
} from "../../test/notes-server.ts";
import { saveNow, write } from "../../test/writing.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";

const WAIT = { timeout: 5000 };
const FIRST = "# Shopping\n\n- Milk";
const MORE = `${FIRST}\n- Bread`;
const DAY = 24 * 60 * 60 * 1000;
const windows: ReturnType<typeof openNotes>[] = [];
let who: Parameters<typeof unsaved>[0];

function open(server: NotesServer) {
  const app = openNotes(server, "/");
  who = app.ctx.session;
  windows.push(app);
  return app;
}
/** Takes the windows away, as a page that ends does, and waits until their texts are free. */
async function end(): Promise<void> {
  for (const app of windows.splice(0)) await app.unmount();
  document.body.replaceChildren();
  await vi.waitFor(async () => {
    expect((await navigator.locks.query()).held).toEqual([]);
  }, WAIT);
}
const isKept = (many: number): Promise<void> =>
  vi.waitFor(async () => {
    expect((await unsaved(who)).here).toBe(many);
  }, WAIT);
const creates = (method = "GET", path = ""): boolean =>
  method === "POST" && path === "/api/files/v1/files";
const offline = (server: NotesServer): void => {
  server.fail = (method, path) => {
    if (creates(method, path)) throw new TypeError("no connection");
    return undefined;
  };
};
/** The server makes the note, and the answer gets lost. Answers how to end that. */
function loseAnswers({ api }: NotesServer): () => void {
  const fetch = api.fetch.bind(api);
  api.fetch = async (path, init) => {
    const response = await fetch(path, init);
    if (creates(init?.method, path)) throw new TypeError("no answer");
    return response;
  };
  return () => {
    api.fetch = fetch;
  };
}
const made = (server: NotesServer) => {
  const before = new Set(filled().files.keys());
  return [...server.files]
    .filter(([id]) => !before.has(id))
    .map(([, file]) => file);
};
async function begin(server: NotesServer, button = "New note") {
  const app = open(server);
  await app.ui.findByRole("tree", undefined, WAIT);
  fireEvent.click(app.ui.getByRole("button", { name: button }));
  const area = await app.ui.findByRole("textbox", { name: /^Text of/ }, WAIT);
  return { ...app, area };
}
/** The page ends after `text` was sent for a new note and no answer came. */
async function unanswered(server: NotesServer, text = FIRST): Promise<void> {
  const { area } = await begin(server);
  const answers = loseAnswers(server);
  write(area, FIRST);
  saveNow(area);
  await vi.waitFor(() => {
    expect(made(server)).toHaveLength(1);
  }, WAIT);
  if (text !== FIRST) write(area, text);
  await isKept(1);
  await end();
  answers();
}

/**
 * This page still has the keys in its memory, which a reloaded one has not. So the lost request is
 * made again under a key that only the text on the device knows.
 */
async function forgetKeys(server: NotesServer): Promise<void> {
  const kept = await Kept.open(who, new AbortController().signal);
  const [one] = (await kept?.take()) ?? [];
  const lost = server.writes.filter(({ method }) => method === "POST").at(-1);
  if (!one?.text.attempt || !lost) await kept?.close();
  if (!one?.text.attempt || !lost)
    throw new Error("The device does not know the lost request");
  expect(one.text.attempt.copyKey).toBe(lost.key);
  const before = filled().files;
  for (const id of server.files.keys())
    if (!before.has(id)) server.files.delete(id);
  const copyKey = `"${crypto.randomUUID()}"`;
  const headers = {
    "Content-Type": "application/json",
    "Idempotency-Key": copyKey,
  };
  await server.api.fetch(lost.path, {
    method: "POST",
    headers,
    body: lost.body,
  });
  expect(made(server)).toHaveLength(1);
  await kept?.put(one.id, {
    ...one.text,
    attempt: { ...one.text.attempt, copyKey },
  });
  await kept?.close();
}

const refuse = (): never => {
  throw new DOMException("refused", "SecurityError");
};

let said: ReturnType<typeof vi.spyOn>[] = [];
beforeEach(() => {
  said = (["log", "info", "warn", "error", "debug"] as const).map((level) =>
    vi.spyOn(console, level),
  );
});
afterEach(async () => {
  vi.useRealTimers();
  try {
    for (const level of said) expect(level).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
    await end();
    await forget(who);
  }
});

it("a_new_note_returns", async () => {
  const server = filled();
  offline(server);
  const { area } = await begin(server);
  write(area, FIRST);
  await isKept(1);
  await end();
  expect(made(server)).toEqual([]);
  server.fail = undefined;
  open(server);
  await isKept(0);
  expect(made(server)).toMatchObject([
    { name: "Shopping.md", parent: BOOK, text: FIRST },
  ]);
});

it("a_new_note_that_is_given_up_goes", async () => {
  const server = filled();
  offline(server);
  const { area } = await begin(server);
  write(area, FIRST);
  await isKept(1);
  write(area, "");
  await isKept(0);
});

describe("After a lost answer", () => {
  it.each([
    ["the same text", FIRST],
    ["newer text", MORE],
  ])("a_lost_answer_makes_one_note: %s", async (_, text) => {
    const server = filled();
    await unanswered(server, text);
    await forgetKeys(server);
    open(server);
    await isKept(0);
    expect(made(server)).toMatchObject([
      { name: "Shopping.md", parent: BOOK, text },
    ]);
    expect(server.writes.some(({ replay }) => replay)).toBe(true);
  });

  it("an_old_key_asks_first", async () => {
    const server = filled();
    await unanswered(server);
    const sent = server.writes.length;
    vi.useFakeTimers({ toFake: ["Date"], now: Date.now() + DAY });
    const { ui } = open(server);
    await userEvent.click(
      await ui.findByRole("button", { name: "Show my text" }, WAIT),
    );
    const dialog = within(await ui.findByRole("dialog", undefined, WAIT));
    expect(dialog.getByRole("region", { name: "Your text" }).textContent).toBe(
      FIRST,
    );
    // The note may be there, so nothing is made before the person said so.
    dialog.getByText(/may already be in Shopping/);
    expect(server.writes).toHaveLength(sent);
    await isKept(1);
    await userEvent.click(
      dialog.getByRole("button", { name: "Save as a new note" }),
    );
    await isKept(0);
    expect(made(server).map(({ text }) => text)).toEqual([FIRST, FIRST]);
  });
});

it("an_old_key_asks_in_an_open_window_too", async () => {
  const server = filled();
  const { ui, area } = await begin(server);
  const answers = loseAnswers(server);
  write(area, FIRST);
  saveNow(area);
  await vi.waitFor(() => {
    expect(made(server)).toHaveLength(1);
  }, WAIT);
  await isKept(1);
  answers();
  const sent = server.writes.length;
  vi.useFakeTimers({ toFake: ["Date"], now: Date.now() + DAY });
  write(area, MORE);
  saveNow(area);
  const show = await ui.findByRole("button", { name: "Show my text" }, WAIT);
  expect(ui.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
  await new Promise((done) => setTimeout(done, 500));
  expect(server.writes.slice(sent)).toEqual([]);
  await userEvent.click(show);
  const dialog = within(await ui.findByRole("dialog", undefined, WAIT));
  expect(dialog.getByRole("region", { name: "Your text" }).textContent).toBe(
    MORE,
  );
  await isKept(1);
});

it.each([
  ["nothing is stored", "never", false],
  ["the newest text is not stored", "later", false],
  ["it is stored", "", true],
])(
  "a_text_set_aside_stops_the_first_close_unless_stored: %s",
  async (_, refused, free) => {
    if (refused === "never")
      vi.spyOn(indexedDB, "open").mockImplementation(refuse);
    const server = filled();
    const { ui, area, close } = await begin(server);
    const answers = loseAnswers(server);
    write(area, FIRST);
    saveNow(area);
    await vi.waitFor(() => {
      expect(made(server)).toHaveLength(1);
    }, WAIT);
    await ui.findAllByText("Not saved: no connection", undefined, WAIT);
    answers();
    if (refused !== "never") await isKept(1);
    if (refused)
      vi.spyOn(IDBObjectStore.prototype, "put").mockImplementation(refuse);
    vi.useFakeTimers({ toFake: ["Date"], now: Date.now() + DAY });
    write(area, MORE);
    saveNow(area);
    const show = await ui.findByRole("button", { name: "Show my text" }, WAIT);
    // The last write may still be on its way.
    await vi.waitFor(() => {
      const leaving = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(leaving);
      expect(leaving.defaultPrevented).toBe(!free);
    }, WAIT);
    expect(await close()).toBe(free);
    await userEvent.click(show);
    const dialog = within(await ui.findByRole("dialog", undefined, WAIT));
    expect(dialog.getByRole("region", { name: "Your text" }).textContent).toBe(
      MORE,
    );
    // Asked a second time, the window goes.
    expect(await close()).toBe(true);
  },
);

it("a_refused_place_still_asks_after_a_reload", async () => {
  const server = filled();
  await unanswered(server);
  vi.useFakeTimers({ toFake: ["Date"], now: Date.now() + DAY });
  const { ui } = open(server);
  await userEvent.click(
    await ui.findByRole("button", { name: "Show my text" }, WAIT),
  );
  const dialog = within(await ui.findByRole("dialog", undefined, WAIT));
  server.fail = (method, path) =>
    creates(method, path)
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  await userEvent.click(
    dialog.getByRole("button", { name: "Save as a new note" }),
  );
  await dialog.findByRole("alert", undefined, WAIT);
  await end();
  server.fail = undefined;
  const again = open(server);
  await again.ui.findByRole("button", { name: "Show my text" }, WAIT);
  expect(made(server)).toHaveLength(1);
});

it("a_sent_note_that_is_emptied_keeps_what_was_sent", async () => {
  const server = filled();
  offline(server);
  const { area } = await begin(server);
  write(area, FIRST);
  saveNow(area);
  await isKept(1);
  await vi.waitFor(() => {
    expect(
      server.log.some((line) => line.startsWith("POST /api/files/v1/files")),
    ).toBe(true);
  }, WAIT);
  await new Promise((done) => setTimeout(done, 300));
  write(area, "#");
  write(area, "");
  await new Promise((done) => setTimeout(done, 600));
  await end();
  server.fail = undefined;
  open(server);
  await isKept(0);
  expect(made(server).map(({ text }) => text)).toEqual([FIRST]);
});

it("the_note_for_today_returns_into_its_folder", async () => {
  const server = filled();
  offline(server);
  const { area } = await begin(server, "Today");
  write(area, "Rain");
  await isKept(1);
  await end();
  server.fail = undefined;
  open(server);
  await isKept(0);
  const [note] = made(server);
  expect(note).toMatchObject({ text: "Rain" });
  expect(note?.name).toMatch(/^\d{4}-\d\d-\d\d\.md$/);
  expect(note?.parent).not.toBe(BOOK);
});

it("a_rescued_text_is_saved_once_after_a_lost_answer", async () => {
  const server = filled();
  const first = openNotes(server, "/");
  who = first.ctx.session;
  await first.unmount();
  first.el.remove();
  const gone = fileId(11);
  server.files.delete(gone);
  const kept = await Kept.open(who, new AbortController().signal);
  const base = { file: gone, etag: '"1"' };
  await kept?.put("one", {
    note: gone,
    book: BOOK,
    parent: BOOK,
    name: "Garden.md",
    text: FIRST,
    base,
  });
  await kept?.close();
  const answers = loseAnswers(server);
  const save = async () => {
    const { ui } = open(server);
    await userEvent.click(
      await ui.findByRole("button", { name: "Show my text" }, WAIT),
    );
    const dialog = within(await ui.findByRole("dialog", undefined, WAIT));
    await userEvent.click(
      dialog.getByRole("button", { name: "Save as a new note" }),
    );
    return dialog;
  };
  await (await save()).findByRole("alert", undefined, WAIT);
  await end();
  answers();
  await forgetKeys(server);
  await save();
  await isKept(0);
  expect(made(server)).toHaveLength(1);
});
