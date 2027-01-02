/** Notes with the browser's real storage: what is on the device while somebody writes, and after. */
import { fireEvent, within } from "@testing-library/dom";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { forget, unsaved } from "@stube/kept";
import { INSUFFICIENT_STORAGE } from "@stube/upload";
import { Desk } from "../../src/notes/desk.ts";
import { hashOf, Kept, type KeptText } from "../../src/notes/kept.ts";
import { Shelf } from "../../src/notes/shelf.ts";
import { note as texts } from "../../src/texts/note-en.ts";
import { window as notes } from "../../src/texts/notes-en.ts";
import { fileId, problem } from "../../test/fixtures.ts";
import {
  BOOK,
  filled,
  notePath,
  type NotesServer,
  openNotes,
} from "../../test/notes-server.ts";
import { saveNow, textOf, write } from "../../test/writing.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";
import "../../src/notes/join.ts";

const GARDEN = fileId(11);
const PATH = notePath(GARDEN);
const WAIT = { timeout: 5000 };
const windows: ReturnType<typeof openNotes>[] = [];
let who: Parameters<typeof unsaved>[0];

function open(server: NotesServer, path = PATH) {
  const app = openNotes(server, path);
  who = app.ctx.session;
  windows.push(app);
  return {
    ...app,
    area: () => app.ui.findByRole("textbox", { name: "Text of Garden" }, WAIT),
    said: () => app.el.querySelector(".said")?.textContent.trim(),
  };
}
/** Takes the windows away, as a page that ends does, and waits until their texts are free. */
async function end(): Promise<void> {
  for (const app of windows.splice(0)) await app.unmount();
  document.body.replaceChildren();
  await vi.waitFor(async () => {
    expect((await navigator.locks.query()).held).toEqual([]);
  }, WAIT);
}
/** The texts on the device, once no window has them. */
async function device(): Promise<KeptText[]> {
  const kept = await Kept.open(who, new AbortController().signal);
  const texts = (await kept?.take())?.map((one) => one.text) ?? [];
  await kept?.close();
  return texts;
}
function warnings(app: ReturnType<typeof open>): string {
  return [
    ...app.calls.toast.map(({ message }) => message),
    ...app.ui.queryAllByRole("alert").map((one) => one.textContent),
    app.el.querySelector(".said")?.textContent ?? "",
  ]
    .filter(Boolean)
    .join(" | ");
}
const count = async (): Promise<number> => (await unsaved(who)).here;
const isKept = (many: number): Promise<void> =>
  vi.waitFor(async () => {
    expect(await count()).toBe(many);
  }, WAIT);
const offline = (server: NotesServer): void => {
  server.fail = (method) => {
    if (method === "PUT") throw new TypeError("no connection");
    return undefined;
  };
};
const garden = (server: NotesServer) => server.files.get(GARDEN);
/** Somebody else saves the note. */
function elsewhere(server: NotesServer, text: string): void {
  const file = garden(server);
  if (!file) return;
  server.earlier.set(GARDEN, [{ text: file.text, version: file.version }]);
  Object.assign(file, { text, version: file.version + 1 });
}
/** Puts a text on the device, as a page left it that ended without warning. */
async function leftBehind(more: Partial<KeptText>): Promise<void> {
  who = openNotesSession();
  const kept = await Kept.open(who, new AbortController().signal);
  const text = {
    note: GARDEN,
    book: BOOK,
    parent: BOOK,
    name: "Garden.md",
    text: "Beans in June",
    base: { file: GARDEN, etag: '"1"', hash: await hashOf("Beans in May") },
    ...more,
  };
  expect(await kept?.put("one", text)).toBe(true);
  await kept?.close();
}
function openNotesSession(): typeof who {
  const app = openNotes(filled(), "/");
  void app.unmount();
  app.el.remove();
  return app.ctx.session;
}
const attempt = async (text: string) => ({
  text,
  name: "Garden.md",
  parent: BOOK,
  key: '"first-key"',
  copyKey: '"first-copy"',
  base: { file: GARDEN, etag: '"1"', hash: await hashOf("Beans in May") },
});

let said: ReturnType<typeof vi.spyOn>[] = [];
beforeEach(async () => {
  await page.viewport(1280, 900);
  said = (["log", "info", "warn", "error", "debug"] as const).map((level) =>
    vi.spyOn(console, level),
  );
});
afterEach(async () => {
  for (const level of said) expect(level).not.toHaveBeenCalled();
  vi.restoreAllMocks();
  await end();
  await forget(who);
});

it("only_unconfirmed_text_is_kept", async () => {
  const server = filled();
  const { area } = open(server);
  const note = await area();
  expect(await count()).toBe(0);
  write(note, "Beans in June");
  await isKept(1);
  saveNow(note);
  await isKept(0);
  expect(garden(server)?.text).toBe("Beans in June");
});

it("an_attempt_is_kept_before_it_is_sent", async () => {
  const server = filled();
  const { area } = open(server);
  const note = await area();
  let there = 0;
  const { api } = server;
  const fetch = api.fetch.bind(api);
  api.fetch = async (path, init) => {
    if (init?.method === "PUT") {
      there = await count();
      throw new TypeError("no answer");
    }
    return fetch(path, init);
  };
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(there).toBe(1);
  }, WAIT);
  await vi.waitFor(async () => {
    expect(await count()).toBe(1);
  });
  await end();
  const [kept] = await device();
  expect(kept?.attempt).toMatchObject({
    text: "Beans in June",
    base: { file: GARDEN, etag: '"1"' },
  });
  expect(JSON.stringify(kept)).not.toContain("Beans in May");
});

it("newer_text_outlives_an_older_answer", async () => {
  const server = filled();
  const { area } = open(server);
  const note = await area();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  let sent = 0;
  let answer = (): void => undefined;
  api.fetch = async (path, init) => {
    if (init?.method === "PUT") {
      sent += 1;
      await new Promise<void>((done) => {
        answer = done;
      });
    }
    return fetch(path, init);
  };
  write(note, "One");
  saveNow(note);
  await vi.waitFor(() => {
    expect(sent).toBe(1);
  }, WAIT);
  write(note, "One two");
  await new Promise((done) => setTimeout(done, 500));
  answer();
  await vi.waitFor(() => {
    expect(garden(server)?.text).toBe("One");
  }, WAIT);
  api.fetch = async (path, init) => {
    if (init?.method === "PUT") throw new TypeError("no connection");
    return fetch(path, init);
  };
  await end();
  const [kept] = await device();
  expect(kept?.text).toBe("One two");
  expect(kept?.base ?? kept?.attempt?.base).toMatchObject({
    etag: '"2"',
    hash: await hashOf("One"),
  });
});

it("a_joined_text_is_confirmed", async () => {
  const server = filled();
  Object.assign(garden(server) ?? {}, { text: "Beans\n\nPeas\n\nCorn" });
  const { area } = open(server);
  const note = await area();
  elsewhere(server, "Beans\n\nPeas\n\nCorn in May");
  write(note, "Beans in June\n\nPeas\n\nCorn");
  await isKept(1);
  saveNow(note);
  await vi.waitFor(() => {
    expect(garden(server)?.text).toBe("Beans in June\n\nPeas\n\nCorn in May");
  }, WAIT);
  await isKept(0);
});

it("a_refused_save_keeps_the_newest_text", async () => {
  const server = filled();
  const { area, ui } = open(server);
  const note = await area();
  server.fail = (method) =>
    method === "PUT"
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  write(note, "Beans in June");
  saveNow(note);
  await ui.findByRole("alert", undefined, WAIT);
  await end();
  const [kept] = await device();
  expect(kept?.text).toBe("Beans in June");
  expect(kept?.attempt).toBeUndefined();
});

it("text_that_is_taken_back_or_given_up_goes", async () => {
  const server = filled();
  const { area, ui } = open(server);
  const note = await area();
  write(note, "Beans in June");
  await isKept(1);
  write(note, "Beans in May");
  await isKept(0);
  server.fail = (method) =>
    method === "PUT"
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  write(note, "Beans in July");
  saveNow(note);
  await userEvent.click(
    await ui.findByRole("button", { name: "Discard my changes" }, WAIT),
  );
  await isKept(0);
});

it("an_undo_after_a_lost_answer_stays_with_the_attempt", async () => {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  // The save lands, but its answer is lost.
  api.fetch = async (path, init) => {
    const answer = await fetch(path, init);
    if (init?.method === "PUT") throw new TypeError("no answer");
    return answer;
  };
  const { area, said } = open(server);
  const note = await area();
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(said()).toBe("Not saved: no connection");
  }, WAIT);
  write(note, "Beans in May");
  await new Promise((done) => setTimeout(done, 600));
  await end();
  expect(garden(server)?.text).toBe("Beans in June");
  const [kept] = await device();
  expect([kept?.text, kept?.attempt?.text]).toEqual([
    "Beans in May",
    "Beans in June",
  ]);
  api.fetch = fetch;
  open(server);
  await vi.waitFor(() => {
    expect(garden(server)?.text).toBe("Beans in May");
  }, WAIT);
  await isKept(0);
});

it("text_typed_while_a_checkbox_is_refused_stays", async () => {
  const server = filled();
  Object.assign(garden(server) ?? {}, { text: "- [ ] Milk\n\nBread" });
  let refuse = (): void => undefined;
  const { api } = server;
  const fetch = api.fetch.bind(api);
  api.fetch = async (path, init) => {
    if (init?.method !== "PUT") return fetch(path, init);
    await new Promise<void>((done) => {
      refuse = done;
    });
    return problem(403, "urn:stube:problem:forbidden", "Forbidden");
  };
  const { area, ui } = open(server);
  const note = await area();
  fireEvent.click(await ui.findByRole("checkbox", { name: /Milk/ }, WAIT));
  write(note, textOf(note).replace("Bread", "Bread and jam"));
  await isKept(1);
  const ending = end();
  const letting = setInterval(() => {
    refuse();
  }, 50);
  await ending;
  clearInterval(letting);
  const [kept] = await device();
  expect(kept?.text).toContain("Bread and jam");
});

it("no_text_the_server_has_is_kept", async () => {
  const server = filled();
  elsewhere(server, "Beans in June");
  await leftBehind({});
  open(server, "/");
  await isKept(0);
  expect(server.writes).toEqual([]);
});

it("the_text_returns_and_saves", async () => {
  const server = filled();
  await leftBehind({});
  offline(server);
  const { area, said } = open(server);
  const note = await area();
  await vi.waitFor(() => {
    expect(textOf(note)).toBe("Beans in June");
    expect(said()).toBe("Not saved: no connection");
  }, WAIT);
  server.fail = undefined;
  window.dispatchEvent(new Event("online"));
  await vi.waitFor(() => {
    expect(garden(server)).toMatchObject({ text: "Beans in June", version: 2 });
  }, WAIT);
  await isKept(0);
});

it("a_text_saves_although_its_note_is_not_opened", async () => {
  const server = filled();
  await leftBehind({});
  offline(server);
  const { ui } = open(server, "/");
  await ui.findByRole("tree", undefined, WAIT);
  await vi.waitFor(() => {
    expect(server.log.some((one) => one.startsWith("PUT"))).toBe(true);
  }, WAIT);
  expect(await count()).toBe(1);
  server.fail = undefined;
  window.dispatchEvent(new Event("online"));
  await vi.waitFor(() => {
    expect(garden(server)?.text).toBe("Beans in June");
  }, WAIT);
  await isKept(0);
});

it("a_change_made_meanwhile_is_kept", async () => {
  const server = filled();
  elsewhere(server, "Beans in May and peas");
  await leftBehind({ text: "Beans, but in June" });
  open(server);
  await isKept(0);
  const texts = [...server.files.values()].map((one) => one.text);
  expect(texts).toContain("Beans in May and peas");
  expect(texts).toContain("Beans, but in June");
});

it("two_texts_of_one_note_are_both_kept", async () => {
  const server = filled();
  await leftBehind({ text: "Beans in June" });
  const kept = await Kept.open(who, new AbortController().signal);
  await kept?.put("two", {
    note: GARDEN,
    book: BOOK,
    parent: BOOK,
    name: "Garden.md",
    text: "Beans in July",
    base: { file: GARDEN, etag: '"1"', hash: await hashOf("Beans in May") },
  });
  await kept?.close();
  open(server);
  await isKept(0);
  const texts = [...server.files.values()].map((one) => one.text);
  expect(texts).toContain("Beans in June");
  expect(texts).toContain("Beans in July");
});

it("an_unanswered_attempt_is_settled_first", async () => {
  const server = filled();
  await leftBehind({
    text: "Beans in June and July",
    attempt: await attempt("Beans in June"),
  });
  open(server);
  await vi.waitFor(() => {
    expect(garden(server)).toMatchObject({
      text: "Beans in June and July",
      version: 3,
    });
  }, WAIT);
  expect(server.writes[0]).toMatchObject({
    key: '"first-key"',
    ifMatch: '"1"',
    text: "Beans in June",
  });
  expect(server.writes.map((one) => one.text)).toEqual([
    "Beans in June",
    "Beans in June and July",
  ]);
  await isKept(0);
});

it.each(["no space", "no upload"])(
  "an_undo_that_fails_after_its_lost_save_landed_stays: %s",
  async (why) => {
    const server = filled();
    elsewhere(server, "Beans in June");
    await leftBehind({
      text: "Beans in May",
      attempt: await attempt("Beans in June"),
    });
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let blocked = false;
    let refused = 0;
    let settled = false;
    api.fetch = async (path, init) => {
      if (blocked) {
        if (why === "no space" && init?.method === "PUT") {
          refused += 1;
          return problem(507, INSUFFICIENT_STORAGE, "No space");
        }
        if (why === "no upload" && path.startsWith("/api/v1/uploads")) {
          refused += 1;
          throw new TypeError("no connection");
        }
      }
      // The lost save is settled first. Everything after it is refused.
      if (init?.method === "PUT" && !settled) blocked = settled = true;
      return fetch(path, init);
    };
    const { area, navigate, ui } = open(server, "/");
    await ui.findByRole("tree", undefined, WAIT);
    await vi.waitFor(() => {
      expect(refused).toBeGreaterThan(0);
    }, WAIT);
    await new Promise((done) => setTimeout(done, 300));
    // Opened after the undo was refused.
    navigate(PATH);
    expect(textOf(await area())).toBe("Beans in May");
    await new Promise((done) => setTimeout(done, 600));
    expect(garden(server)?.text).toBe("Beans in June");
    expect(await count()).toBe(1);
    blocked = false;
    window.dispatchEvent(new Event("online"));
    await vi.waitFor(() => {
      expect(garden(server)?.text).toBe("Beans in May");
    }, WAIT);
    await isKept(0);
  },
);

it("a_text_is_deleted_only_when_the_server_took_what_the_page_shows", async () => {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  // The save lands, but its answer is lost.
  let lose = true;
  api.fetch = async (path, init) => {
    const answer = await fetch(path, init);
    if (lose && init?.method === "PUT") throw new TypeError("no answer");
    return answer;
  };
  const { ctx, unmount } = openNotes(server, "/");
  await unmount();
  who = ctx.session;
  const desk = new Desk(server.api, texts, new Shelf(ctx, () => undefined));
  try {
    const base = { file: GARDEN, etag: '"1"', text: "Beans in May" };
    const draft = {
      base,
      book: BOOK,
      parent: BOOK,
      name: "Garden.md",
      text: "Beans in June",
    };
    expect((await desk.save(GARDEN, draft)).unsure).toBe(true);
    desk.typed(GARDEN, { ...draft, text: "Beans in May" });
    desk.release(GARDEN, base);
    await vi.waitFor(async () => {
      expect(garden(server)).toMatchObject({
        text: "Beans in June",
        version: 2,
      });
      expect(await count()).toBe(1);
    }, WAIT);
    lose = false;
    // The window saves everything: June is replayed, then the undo takes over.
    expect(await desk.saveAll()).toBe(true);
    expect(garden(server)).toMatchObject({ text: "Beans in May", version: 3 });
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden"))
        .map(({ name }) => name),
    ).toEqual(["Garden.md"]);
    await isKept(0);
  } finally {
    await desk.close();
  }
});

it.each(
  ([403, 404] as const).flatMap((status) =>
    (["stay", "leave"] as const).map((mode) => [status, mode] as const),
  ),
)(
  "a_refused_undo_while_open_is_dropped_from_the_device: %i %s",
  async (status, mode) => {
    const server = filled();
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let puts = 0;
    api.fetch = async (path, init) => {
      if (init?.method === "PUT") {
        puts += 1;
        if (puts === 1) {
          await fetch(path, init);
          throw new TypeError("no answer");
        }
        if (puts === 3)
          return problem(
            status,
            status === 403
              ? "urn:stube:problem:forbidden"
              : "urn:stube:problem:not-found",
            "Refused",
          );
      }
      return fetch(path, init);
    };
    const app = open(server);
    const note = await app.area();
    write(note, "Beans in June");
    saveNow(note);
    await vi.waitFor(() => {
      expect(app.said()).toBe("Not saved: no connection");
    }, WAIT);
    expect(garden(server)).toMatchObject({ text: "Beans in June", version: 2 });
    write(note, "Beans in May");
    await isKept(1);
    if (mode === "stay") saveNow(note);
    else
      await userEvent.click(
        app.ui.getByRole("treeitem", { name: "Backpack repair" }),
      );
    const why =
      status === 403
        ? "You can view this note but not change it."
        : "You can no longer open this note.";
    await vi.waitFor(() => {
      expect(puts).toBe(3);
      if (mode === "stay") expect(textOf(note)).toBe("Beans in June");
      const said = warnings(app);
      expect(said.split(why).length - 1).toBe(1);
      expect(said).toMatch(/undo/i);
    }, WAIT);
    await isKept(0);
    expect(await device()).toEqual([]);
    if (mode === "leave") {
      fireEvent.click(app.ui.getByRole("treeitem", { name: "Garden" }));
      expect(textOf(await app.area())).toBe("Beans in June");
    }
    const sent = puts;
    await end();
    const again = open(server);
    const reopened = await again.area();
    expect(textOf(reopened)).toBe("Beans in June");
    await new Promise((done) => setTimeout(done, 600));
    expect(puts).toBe(sent);
    expect(garden(server)).toMatchObject({ text: "Beans in June", version: 2 });
    await isKept(0);
  },
);

it.each([
  [403, "next open"],
  [404, "next open"],
  [403, "left"],
  [403, "gone"],
  [403, "no storage"],
] as const)(
  "a_refused_undo_during_close_keeps_the_text_on_the_device: %i %s",
  async (status, mode) => {
    if (mode === "no storage")
      vi.spyOn(indexedDB, "open").mockImplementation(() => {
        throw new DOMException("refused", "SecurityError");
      });
    const server = filled();
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let puts = 0;
    let refuse = true;
    let reached = (): void => undefined;
    let release = (): void => undefined;
    const third = new Promise<void>((done) => {
      reached = done;
    });
    const gate = new Promise<void>((done) => {
      release = done;
    });
    api.fetch = async (path, init) => {
      if (init?.method === "PUT") {
        puts += 1;
        if (puts === 1) {
          await fetch(path, init);
          throw new TypeError("no answer");
        }
        if (puts >= 3 && refuse) {
          if (mode === "left" && puts === 3) {
            reached();
            await gate;
          }
          return problem(
            status,
            status === 403
              ? "urn:stube:problem:forbidden"
              : "urn:stube:problem:not-found",
            "Refused",
          );
        }
      }
      return fetch(path, init);
    };
    const app = open(server);
    const note = await app.area();
    write(note, "Beans in June");
    saveNow(note);
    await vi.waitFor(() => {
      expect(app.said()).toBe("Not saved: no connection");
    }, WAIT);
    write(note, "Beans in May");
    await isKept(mode === "no storage" ? 0 : 1);
    if (mode === "left") {
      await userEvent.click(
        app.ui.getByRole("treeitem", { name: "Backpack repair" }),
      );
      await third;
      const closing = app.close();
      release();
      expect(await closing).toBe(false);
    } else {
      expect(await app.close()).toBe(false);
    }
    expect(app.calls.toast.at(-1)).toMatchObject({
      message: notes.unsaved,
      opts: { kind: "error" },
    });
    if (mode !== "left") expect(textOf(await app.area())).toBe("Beans in May");
    await isKept(mode === "no storage" ? 0 : 1);
    expect(await app.close()).toBe(true);
    await end();
    if (mode === "no storage") {
      expect(await device()).toEqual([]);
      refuse = false;
      const again = open(server);
      expect(textOf(await again.area())).toBe("Beans in June");
      expect(garden(server)).toMatchObject({
        text: "Beans in June",
        version: 2,
      });
      await isKept(0);
      return;
    }
    expect((await device())[0]?.text).toBe("Beans in May");
    await isKept(1);
    if (mode === "gone") {
      server.files.delete(GARDEN);
      server.fail = (_, path) =>
        path.includes(GARDEN.split(":").at(-1) ?? "")
          ? problem(404, "urn:stube:problem:not-found", "Not found")
          : undefined;
      const again = open(server, "/");
      await userEvent.click(
        await again.ui.findByRole("button", { name: "Show my text" }, WAIT),
      );
      const dialog = within(
        await again.ui.findByRole("dialog", undefined, WAIT),
      );
      expect(
        dialog.getByRole("region", { name: "Your text" }).textContent,
      ).toBe("Beans in May");
      expect(await count()).toBe(1);
      return;
    }
    refuse = false;
    const again = open(server);
    const reopened = await again.area();
    await vi.waitFor(() => {
      expect(garden(server)).toMatchObject({
        text: "Beans in May",
        version: 3,
      });
    }, WAIT);
    expect(textOf(reopened)).toBe("Beans in May");
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden"))
        .map(({ name }) => name),
    ).toEqual(["Garden.md"]);
    await isKept(0);
  },
);

it.each(["retry", "typing", "rescue", "hidden"] as const)(
  "a_refused_undo_after_blocked_close_does_not_retry_by_itself: %s",
  async (mode) => {
    const server = filled();
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let puts = 0;
    let refuse = true;
    api.fetch = async (path, init) => {
      if (init?.method === "PUT") {
        puts += 1;
        if (puts === 1) {
          await fetch(path, init);
          throw new TypeError("no answer");
        }
        if (puts >= 3 && refuse)
          return problem(403, "urn:stube:problem:forbidden", "Refused");
      }
      return fetch(path, init);
    };
    const app = open(server);
    const note = await app.area();
    write(note, "Beans in June");
    saveNow(note);
    await vi.waitFor(() => {
      expect(app.said()).toBe("Not saved: no connection");
    }, WAIT);
    write(note, "Beans in May");
    await isKept(1);
    expect(await app.close()).toBe(false);
    const sent = puts;
    if (mode === "hidden") {
      await app.ui.findByRole("button", { name: "Save note" }, WAIT);
      const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
      try {
        document.dispatchEvent(new Event("visibilitychange"));
      } finally {
        hidden.mockRestore();
      }
    }
    await new Promise((done) => setTimeout(done, 5500));
    expect(puts).toBe(sent);
    await isKept(1);
    if (mode === "hidden") {
      expect(await app.close()).toBe(true);
      expect(puts).toBe(sent);
      await end();
      expect((await device())[0]?.text).toBe("Beans in May");
      await isKept(1);
      return;
    }
    if (mode === "rescue") {
      expect(await app.close()).toBe(true);
      expect(puts).toBe(sent);
      await end();
      expect((await device())[0]?.text).toBe("Beans in May");
      await isKept(1);
      server.files.delete(GARDEN);
      server.fail = (_, path) =>
        path.includes(GARDEN.split(":").at(-1) ?? "")
          ? problem(404, "urn:stube:problem:not-found", "Not found")
          : undefined;
      const again = open(server, "/");
      await userEvent.click(
        await again.ui.findByRole("button", { name: "Show my text" }, WAIT),
      );
      const dialog = within(
        await again.ui.findByRole("dialog", undefined, WAIT),
      );
      expect(
        dialog.getByRole("region", { name: "Your text" }).textContent,
      ).toBe("Beans in May");
      expect(await count()).toBe(1);
      return;
    }
    refuse = false;
    if (mode === "retry") {
      await userEvent.click(app.ui.getByRole("button", { name: "Save note" }));
      await vi.waitFor(() => {
        expect(garden(server)).toMatchObject({
          text: "Beans in May",
          version: 3,
        });
      }, WAIT);
      expect(textOf(await app.area())).toBe("Beans in May");
      await isKept(0);
      return;
    }
    const typed = await app.area();
    write(typed, "Beans in May and peas");
    await vi.waitFor(
      () => {
        expect(garden(server)).toMatchObject({
          text: "Beans in May and peas",
          version: 3,
        });
      },
      { timeout: 9000 },
    );
    expect(textOf(typed)).toBe("Beans in May and peas");
    await isKept(0);
  },
);

it("a_refused_lost_undo_during_close_keeps_the_undo_without_its_withdrawn_attempt", async () => {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  let puts = 0;
  api.fetch = async (path, init) => {
    if (init?.method === "PUT") {
      puts += 1;
      if (puts === 1) throw new TypeError("no connection");
      if (puts >= 2)
        return problem(403, "urn:stube:problem:forbidden", "Refused");
    }
    return fetch(path, init);
  };
  const app = open(server);
  const note = await app.area();
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(app.said()).toBe("Not saved: no connection");
  }, WAIT);
  write(note, "Beans in May");
  await isKept(1);
  expect(await app.close()).toBe(false);
  expect(puts).toBe(2);
  await isKept(1);
  expect(await app.close()).toBe(true);
  expect(puts).toBe(2);
  await end();
  const [kept] = await device();
  expect(kept).toMatchObject({ text: "Beans in May", undo: true });
  expect(kept?.attempt).toBeUndefined();
  expect(JSON.stringify(kept)).not.toContain("June");
  await isKept(1);
  const again = open(server);
  const reopened = await again.area();
  const why = "You can view this note but not change it.";
  await vi.waitFor(() => {
    expect(puts).toBe(3);
    expect(textOf(reopened)).toBe("Beans in May");
    const said = warnings(again);
    expect(said.split(why).length - 1).toBe(1);
    expect(said).toMatch(/undo/i);
  }, WAIT);
  await isKept(0);
  expect(await device()).toEqual([]);
});

it("a_refused_lost_undo_then_newer_typing_reopens_without_withdrawn_words", async () => {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  let puts = 0;
  let offline = false;
  api.fetch = async (path, init) => {
    if (init?.method === "PUT") {
      puts += 1;
      if (puts === 1 || offline) throw new TypeError("no connection");
      if (puts === 2)
        return problem(403, "urn:stube:problem:forbidden", "Refused");
    }
    return fetch(path, init);
  };
  const app = open(server);
  const note = await app.area();
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(app.said()).toBe("Not saved: no connection");
  }, WAIT);
  write(note, "Beans in May");
  await isKept(1);
  expect(await app.close()).toBe(false);
  const again = await app.area();
  await app.ui.findByRole("button", { name: "Save note" }, WAIT);
  const newer = "Beans in May and peas";
  offline = true;
  write(again, newer);
  await end();
  const [kept] = await device();
  expect(kept?.text).toBe(newer);
  expect(JSON.stringify(kept)).not.toContain("June");
  offline = false;
  const reopened = open(server);
  expect(textOf(await reopened.area())).toBe(newer);
  await vi.waitFor(() => {
    expect(garden(server)).toMatchObject({ text: newer, version: 2 });
  }, WAIT);
  expect(
    [...server.files.values()]
      .filter(({ name }) => name.startsWith("Garden"))
      .map(({ name }) => name),
  ).toEqual(["Garden.md"]);
  expect(server.writes.filter(({ text }) => text.includes("June"))).toEqual([]);
  expect(server.writes.map(({ text }) => text)).toEqual([newer]);
  expect(puts).toBe(4);
  await isKept(0);
});

async function landedLostClose() {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  let puts = 0;
  let refuse = true;
  let failRead = false;
  api.fetch = async (path, init = {}) => {
    const method = (init.method ?? "GET").toUpperCase();
    if (method === "PUT") {
      puts += 1;
      if (puts === 1) {
        await fetch(path, init);
        throw new TypeError("no answer");
      }
      if (refuse) return problem(403, "urn:stube:problem:forbidden", "Refused");
    }
    if (failRead && method === "GET" && path.endsWith("/content"))
      throw new TypeError("Failed to fetch");
    return fetch(path, init);
  };
  const app = open(server);
  const note = await app.area();
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(app.said()).toBe("Not saved: no connection");
  }, WAIT);
  write(note, "Beans in May");
  await isKept(1);
  return {
    server,
    app,
    puts: () => puts,
    allow: () => {
      refuse = false;
      failRead = false;
    },
    failRead: () => {
      failRead = true;
    },
    refuse: () => {
      refuse = true;
    },
  };
}

it("landed_lost_replay_refused_403_during_close_reopens_and_undos_when_permission_returns", async () => {
  const { server, app, puts, allow } = await landedLostClose();
  expect(await app.close()).toBe(false);
  expect(puts()).toBe(2);
  await isKept(1);
  await end();
  const kept = (await device())[0];
  expect(kept).toMatchObject({ text: "Beans in May", undo: true });
  expect(kept?.base).toMatchObject({ etag: '"2"' });
  allow();
  const again = open(server);
  const reopened = await again.area();
  await vi.waitFor(() => {
    expect(garden(server)).toMatchObject({ text: "Beans in May", version: 3 });
    expect(textOf(reopened)).toBe("Beans in May");
  }, WAIT);
  expect(puts()).toBeGreaterThanOrEqual(3);
  await isKept(0);
  expect(await device()).toEqual([]);
});

it("landed_lost_replay_refused_403_during_close_reopens_unsaved_when_still_refused", async () => {
  const { server, app, puts } = await landedLostClose();
  expect(await app.close()).toBe(false);
  expect(puts()).toBe(2);
  await isKept(1);
  await end();
  const again = open(server);
  const reopened = await again.area();
  const why = "You can view this note but not change it.";
  await vi.waitFor(() => {
    expect(puts()).toBeGreaterThanOrEqual(3);
    expect(garden(server)).toMatchObject({ text: "Beans in June", version: 2 });
    expect(textOf(reopened)).toBe("Beans in June");
    const said = warnings(again);
    expect(said.split(why).length - 1).toBe(1);
    expect(said).toMatch(/undo/i);
    expect(said).not.toMatch(/saved now/i);
  }, WAIT);
  await isKept(0);
  expect(await device()).toEqual([]);
});

it.each(["failed read", "remote diverged"] as const)(
  "unverified_equal_base_undo_after_close_does_not_report_saved: %s",
  async (mode) => {
    const { server, app, allow, failRead } = await landedLostClose();
    if (mode === "failed read") failRead();
    else {
      const file = garden(server);
      if (!file) throw new Error("no Garden");
      file.text = "Beans in June and peas";
      file.version = 3;
    }
    expect(await app.close()).toBe(false);
    await isKept(1);
    await end();
    allow();
    const again = open(server);
    const reopened = await again.area();
    const remote =
      mode === "failed read" ? "Beans in June" : "Beans in June and peas";
    const version = mode === "failed read" ? 2 : 3;
    await vi.waitFor(() => {
      expect(garden(server)).toMatchObject({ text: remote, version });
      expect(textOf(reopened)).toBe(remote);
      const said = warnings(again);
      expect(said).not.toMatch(/saved now/i);
      expect(said).not.toMatch(/\bSaved\b/);
      expect(said).toMatch(/undo/i);
    }, WAIT);
    await isKept(0);
    expect(await device()).toEqual([]);
  },
);

it("a_refused_undo_reopened_while_still_refused_warns_once_and_drops_it", async () => {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  let puts = 0;
  api.fetch = async (path, init) => {
    if (init?.method === "PUT") {
      puts += 1;
      if (puts === 1) {
        await fetch(path, init);
        throw new TypeError("no answer");
      }
      if (puts >= 3)
        return problem(403, "urn:stube:problem:forbidden", "Refused");
    }
    return fetch(path, init);
  };
  const app = open(server);
  const note = await app.area();
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(app.said()).toBe("Not saved: no connection");
  }, WAIT);
  write(note, "Beans in May");
  await isKept(1);
  expect(await app.close()).toBe(false);
  expect(await app.close()).toBe(true);
  await end();
  expect((await device())[0]?.text).toBe("Beans in May");
  await isKept(1);
  const before = puts;
  const again = open(server);
  const reopened = await again.area();
  const why = "You can view this note but not change it.";
  await vi.waitFor(() => {
    expect(puts).toBe(before + 1);
    expect(textOf(reopened)).toBe("Beans in June");
    const said = warnings(again);
    expect(said.split(why).length - 1).toBe(1);
    expect(said).toMatch(/undo/i);
  }, WAIT);
  await isKept(0);
  expect(await device()).toEqual([]);
  const sent = puts;
  await end();
  const third = open(server);
  expect(textOf(await third.area())).toBe("Beans in June");
  await new Promise((done) => setTimeout(done, 600));
  expect(puts).toBe(sent);
  expect(garden(server)).toMatchObject({ text: "Beans in June", version: 2 });
  await isKept(0);
});

describe("the desk behind an open page", () => {
  const base = { file: GARDEN, etag: '"1"', text: "Beans in May" };
  const page = (text: string) => ({
    base,
    book: BOOK,
    parent: BOOK,
    name: "Garden.md",
    text,
  });
  const desks: Desk[] = [];
  const deskOf = async (server: NotesServer): Promise<Desk> => {
    const { ctx, unmount } = openNotes(server, "/");
    await unmount();
    who = ctx.session;
    const desk = new Desk(server.api, texts, new Shelf(ctx, () => undefined));
    desks.push(desk);
    return desk;
  };
  const close = async (): Promise<void> => {
    await Promise.all(desks.splice(0).map((desk) => desk.close()));
  };
  afterEach(close);

  it("a_second_release_after_a_stale_save_keeps_the_newest_text", async () => {
    const server = filled();
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let held = false;
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    api.fetch = async (path, init) => {
      if (init?.method === "PUT" && !held) {
        held = true;
        await gate;
      }
      return fetch(path, init);
    };
    const desk = await deskOf(server);
    const base = { file: GARDEN, etag: '"1"', text: "Beans in May" };
    const june = {
      base,
      book: BOOK,
      parent: BOOK,
      name: "Garden.md",
      text: "Beans in June",
    };
    const saving = desk.save(GARDEN, june);
    await vi.waitFor(() => {
      expect(held).toBe(true);
    }, WAIT);
    desk.typed(GARDEN, { ...june, text: "Beans in May" });
    desk.release(GARDEN, base);
    free();
    expect((await saving).written?.base?.text).toBe("Beans in June");
    desk.typed(GARDEN, { ...june, text: "Beans in May" });
    desk.release(GARDEN, base);
    await new Promise((done) => setTimeout(done, 600));
    expect([garden(server)?.text, await count()]).toEqual(["Beans in June", 1]);
    const { written, unsure } = await desk.save(GARDEN, {
      ...june,
      text: "Beans in May",
    });
    expect(unsure).toBeUndefined();
    expect(garden(server)).toMatchObject({ text: "Beans in May", version: 3 });
    desk.release(GARDEN, written?.base);
    await isKept(0);
  });

  it("an_undo_without_room_waits_after_its_lost_save_was_settled", async () => {
    const server = filled();
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let puts = 0;
    let room = false;
    api.fetch = async (path, init) => {
      if (init?.method !== "PUT") return fetch(path, init);
      puts += 1;
      if (puts > 2 && !room)
        return problem(507, INSUFFICIENT_STORAGE, "No space");
      const answer = await fetch(path, init);
      if (puts === 1) throw new TypeError("no answer");
      return answer;
    };
    const desk = await deskOf(server);
    expect((await desk.save(GARDEN, page("Beans in June"))).unsure).toBe(true);
    // The replay settles June. Then May is refused.
    expect((await desk.save(GARDEN, page("Beans in May"))).later).toBe(true);
    expect([puts, garden(server)?.text]).toEqual([3, "Beans in June"]);
    desk.release(GARDEN, base);
    await new Promise((done) => setTimeout(done, 400));
    expect([desk.waiting, await count()]).toEqual([true, 1]);
    room = true;
    expect(await desk.saveAll()).toBe(true);
    expect(garden(server)?.text).toBe("Beans in May");
    await isKept(0);
  });

  it.each(["resume", "saveAll"] as const)(
    "older_text_that_is_sent_again_leaves_the_newest: %s",
    async (how) => {
      const server = filled();
      elsewhere(server, "Beans in June");
      offline(server);
      await leftBehind({
        text: "Beans in May",
        attempt: await attempt("Beans in June"),
      });
      const desk = await deskOf(server);
      // The page opens with the undone text, and the person types on.
      expect((await desk.left(GARDEN))?.text).toBe("Beans in May");
      desk.typed(GARDEN, page("Beans in May and peas"));
      if (how === "resume") await desk.resume(() => undefined);
      else await desk.saveAll();
      await close();
      expect((await device())[0]?.text).toBe("Beans in May and peas");
    },
  );

  it("a_page_that_types_saves_by_itself", async () => {
    const server = filled();
    elsewhere(server, "Beans in June");
    offline(server);
    await leftBehind({
      text: "Beans in May",
      attempt: await attempt("Beans in June"),
    });
    const desk = await deskOf(server);
    await desk.left(GARDEN);
    await desk.resume(() => undefined);
    const sent = server.log.length;
    expect(sent).toBeGreaterThan(0);
    desk.typed(GARDEN, page("Beans in May and peas"));
    await desk.resume(() => undefined);
    expect(server.log.length).toBe(sent);
  });
});

it("a_text_that_becomes_free_later_is_saved_too", async () => {
  const server = filled();
  const { api } = server;
  const fetch = api.fetch.bind(api);
  let fail = (): void => undefined;
  let held = false;
  let away = true;
  api.fetch = async (path, init) => {
    if (init?.method === "PUT" && held && away)
      throw new TypeError("no connection");
    if (init?.method === "PUT" && !held) {
      held = true;
      await new Promise<void>((_, failed) => {
        fail = () => {
          failed(new TypeError("no answer"));
        };
      });
    }
    return fetch(path, init);
  };
  const first = open(server);
  const note = await first.area();
  write(note, "Beans in June");
  saveNow(note);
  await vi.waitFor(() => {
    expect(held).toBe(true);
  }, WAIT);
  await first.unmount();
  // The save of the window before still runs, so its text is not free yet.
  const { ui } = open(server, "/");
  await ui.findByRole("tree", undefined, WAIT);
  await new Promise((done) => setTimeout(done, 400));
  expect([await count(), garden(server)?.text]).toEqual([1, "Beans in May"]);
  fail();
  await vi.waitFor(async () => {
    expect((await navigator.locks.query()).held).toEqual([]);
  }, WAIT);
  away = false;
  await vi.waitFor(async () => {
    window.dispatchEvent(new Event("online"));
    expect(garden(server)?.text).toBe("Beans in June");
    expect(await count()).toBe(0);
  }, WAIT);
});

describe("a note the person cannot open any more", () => {
  const lost = async (status = 404) => {
    const server = filled();
    await leftBehind({
      text: "Beans in June",
      attempt: await attempt("Beans in Ju"),
    });
    if (status === 404) server.files.delete(GARDEN);
    server.fail = (_, path) =>
      path.includes(GARDEN.split(":").at(-1) ?? "")
        ? problem(status, "urn:stube:problem:not-found", "Not found")
        : undefined;
    const app = open(server, "/");
    await userEvent.click(
      await app.ui.findByRole("button", { name: "Show my text" }, WAIT),
    );
    const dialog = within(await app.ui.findByRole("dialog", undefined, WAIT));
    expect(dialog.getByRole("region", { name: "Your text" }).textContent).toBe(
      "Beans in June",
    );
    return { ...app, server, dialog };
  };

  it.each([404, 403])(
    "without_access_the_words_can_be_saved: %i",
    async (status) => {
      const { server, dialog } = await lost(status);
      expect(await count()).toBe(1);
      await userEvent.click(
        dialog.getByRole("button", { name: "Save as a new note" }),
      );
      await isKept(0);
      const made = [...server.files].filter(
        ([id, one]) => id !== GARDEN && one.text === "Beans in June",
      );
      expect(made).toHaveLength(1);
      expect(made[0]?.[1].parent).toBe(BOOK);
    },
  );

  it("without_access_the_words_can_be_copied_and_stay", async () => {
    const { dialog, server } = await lost();
    const writing = vi
      .spyOn(navigator.clipboard, "writeText")
      .mockRejectedValueOnce(new Error("no"));
    await userEvent.click(dialog.getByRole("button", { name: "Copy text" }));
    await dialog.findByRole("alert", undefined, WAIT);
    writing.mockResolvedValueOnce();
    await userEvent.click(dialog.getByRole("button", { name: "Copy text" }));
    expect(writing).toHaveBeenLastCalledWith("Beans in June");
    await new Promise((done) => setTimeout(done, 300));
    expect(await count()).toBe(1);
    expect(dialog.getByRole("region", { name: "Your text" }).textContent).toBe(
      "Beans in June",
    );
    expect(server.writes).toEqual([]);
  });

  it("the_words_are_deleted_only_after_a_question", async () => {
    const { ui, dialog, server } = await lost();
    const ask = () =>
      userEvent.click(
        dialog.getByRole("button", { name: "Delete from this device" }),
      );
    await ask();
    await dialog.findByText(/Stube has no other copy of it/, undefined, WAIT);
    const cancel = dialog.getByRole("button", { name: "Cancel" });
    expect((cancel.getRootNode() as Document | ShadowRoot).activeElement).toBe(
      cancel,
    );
    await userEvent.click(cancel);
    expect(await count()).toBe(1);
    await ask();
    await userEvent.click(dialog.getByRole("button", { name: "Delete" }));
    await isKept(0);
    expect(ui.queryByRole("button", { name: "Show my text" })).toBeNull();
    expect(server.writes).toEqual([]);
  });

  it("a_copy_that_fails_and_later_keep_the_text", async () => {
    const { server, dialog, ui } = await lost();
    const { fail } = server;
    server.fail = (method, path, init) => {
      if (method === "POST" && path.endsWith("/files"))
        throw new TypeError("no connection");
      return fail?.(method, path, init);
    };
    await userEvent.click(
      dialog.getByRole("button", { name: "Save as a new note" }),
    );
    await dialog.findByRole("alert", undefined, WAIT);
    await userEvent.click(dialog.getByRole("button", { name: "Later" }));
    await ui.findByRole("button", { name: "Show my text" }, WAIT);
    expect(await count()).toBe(1);
  });

  it("a_refused_save_can_go_to_a_note_of_ones_own", async () => {
    const server = filled();
    const { area, ui } = open(server);
    const note = await area();
    server.fail = (method) =>
      method === "PUT"
        ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
        : undefined;
    write(note, "Beans in June");
    saveNow(note);
    await userEvent.click(
      await ui.findByRole("button", { name: "Save a copy in my Home" }, WAIT),
    );
    await isKept(0);
    expect(
      [...server.files.values()].filter((one) => one.text === "Beans in June"),
    ).toHaveLength(1);
  });
});

it("without_storage_it_says_so", async () => {
  vi.spyOn(indexedDB, "open").mockImplementation(() => {
    throw new DOMException("refused", "SecurityError");
  });
  const server = filled();
  const { area, ui } = open(server);
  const note = await area();
  offline(server);
  write(note, "Beans in June");
  saveNow(note);
  await ui.findByText(
    /This browser does not keep unsaved text/,
    undefined,
    WAIT,
  );
  server.fail = undefined;
  saveNow(note);
  await vi.waitFor(() => {
    expect(garden(server)?.text).toBe("Beans in June");
    expect(ui.queryByText(/does not keep unsaved text/)).toBeNull();
  }, WAIT);
});
