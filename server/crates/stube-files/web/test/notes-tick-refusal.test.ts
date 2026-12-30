import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import "../src/notes/join.ts";
import { fileId, problem } from "./fixtures.ts";
import { BOOK, filled, type NotesServer, notePath, openNotes } from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf, write } from "./writing.ts";

const GARDEN = fileId(11);
const base = "- [ ] Milk\n\nOne\n\nTwo\n\nMiddle\n\nTail";
const their = base.replace("Tail", "Tail THEIRS");
const ticked = (text: string): string => text.replace("[ ]", "[x]");
const cleanup: (() => unknown)[] = [];
beforeAll(parseInPage);
beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["setTimeout", "clearTimeout", "Date"],
    shouldAdvanceTime: true,
  });
});
afterEach(async () => {
  vi.useRealTimers();
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});
const pass = (ms: number): Promise<unknown> => vi.advanceTimersByTimeAsync(ms);
const settle = async (): Promise<void> => {
  for (let i = 0; i < 30; i++) {
    await pass(500);
    await new Promise((resolve) => setImmediate(resolve));
  }
};
const until = async (done: () => boolean): Promise<boolean> => {
  for (let i = 0; i < 60 && !done(); i++) {
    await pass(1000);
    await new Promise((resolve) => setImmediate(resolve));
  }
  return done();
};
const reason = (status: number): string =>
  status === 403
    ? "You can view this note but not change it."
    : status === 404
      ? "You can no longer open this note."
      : "There isn't enough storage space.";
const denied = (status: number): Response =>
  problem(
    status,
    status === 403
      ? "urn:stube:problem:forbidden"
      : status === 404
        ? "urn:stube:problem:not-found"
        : "urn:stube:problem:insufficient-storage",
    "Refused",
  );
const gardenFiles = (server: NotesServer) =>
  [...server.files.values()]
    .filter(({ name }) => name.startsWith("Garden"))
    .map(({ name, text }) => [name, text])
    .sort();

interface Case {
  readonly status?: number | undefined;
  readonly offline?: boolean | undefined;
  readonly late: boolean;
  readonly other: boolean;
  readonly keep: boolean;
}

async function setup(c: Case) {
  const status = c.status ?? 403;
  const server = filled();
  server.files.set(GARDEN, { name: "Garden.md", parent: BOOK, text: base, version: 1 });
  let gate: Promise<void> | undefined;
  let free = (): void => undefined;
  let held = 0;
  let put = 0;
  const puts: (string | null)[] = [];
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      const method = (init.method ?? "GET").toUpperCase();
      const content = path.endsWith("/content");
      const isPut = method === "PUT" && content;
      const isRead = method === "GET" && content;
      if (isPut) {
        put += 1;
        puts.push(new Headers(init.headers).get("if-match"));
      }
      const tickPut = c.offline ? put <= 2 : put === (c.other ? 2 : 1);
      if (isPut && tickPut) {
        if (c.late && (!c.other || c.offline)) {
          held += 1;
          await gate;
        }
        if (c.offline) throw new TypeError("Failed to fetch");
        return denied(status);
      }
      if (isRead && gate && c.late && c.other && !c.offline) {
        const response = await api.fetch(path, init);
        held += 1;
        await gate;
        return response;
      }
      return api.fetch(path, init);
    },
  };
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  if (c.late) {
    gate = new Promise<void>((resolve) => {
      free = resolve;
    });
  }
  if (c.other) {
    const file = server.files.get(GARDEN);
    if (file) {
      file.text = their;
      file.version = 2;
    }
  }
  const milk = (): HTMLElement =>
    app.ui.getByRole("checkbox", { name: /Milk/ });
  fireEvent.click(milk());
  await pass(c.keep ? 300 : 200);
  write(area, textOf(area).replace("Two", "Two MINE"));
  if (!c.keep) {
    await pass(100);
    write(area, textOf(area).replace("Two MINE", "Two"));
  }
  if (c.late) {
    await pass(10_000);
    expect(held).toBeGreaterThan(0);
    free();
    gate = undefined;
  }
  await settle();
  const said = (): string => app.el.querySelector(".said")?.textContent ?? "";
  return { ...app, server, area, puts, said };
}

const refusedCases = ([false, true] as const).flatMap((late) =>
  ([false, true] as const).flatMap((other) =>
    ([false, true] as const).map(
      (keep) =>
        [
          `${late ? "late" : "early"}_${other ? "other" : "alone"}_${keep ? "kept" : "undone"}`,
          { status: 403, late, other, keep },
        ] as const,
    ),
  ),
);

const refusalMatrix = [403, 404].flatMap((status) =>
  refusedCases.map(([name, shape]) => [status, name, { ...shape, status }] as const),
);

it.each(refusalMatrix)(
  "refused_tick_%i_%s_stops_without_extra_writes",
  async (status, _name, c) => {
    const { ui, server, area, puts, calls, said } = await setup(c);
    const kept = c.keep ? ticked(base).replace("Two", "Two MINE") : ticked(base);
    const alert = ui.getByRole("alert").querySelector("p")?.textContent ?? "";
    expect({
      status: said(),
      page: textOf(area),
      file: gardenFiles(server),
      alert,
      reasonCount:
        [...calls.toast.map(({ message }) => message), alert].join("|").split(reason(status))
          .length - 1,
    }).toEqual({
      status: "Not saved",
      page: kept,
      file: [["Garden.md", c.other ? their : base]],
      alert: `${reason(status)} Nothing was saved. Your text is still here.`,
      reasonCount: 1,
    });
    expect(puts.length).toBe(c.other ? 2 : 1);
    const attempts = puts.length;
    await pass(120_000);
    await settle();
    expect(puts.length).toBe(attempts);
    expect(gardenFiles(server)).toEqual([["Garden.md", c.other ? their : base]]);
  },
  120_000,
);

it.each([403, 404] as const)(
  "save_note_retries_once_and_joins_their_text_after_refusal_%i",
  async (status) => {
    const { ui, server, area, puts, said } = await setup({
      status,
      late: false,
      other: true,
      keep: true,
    });
    expect(textOf(area)).toBe(ticked(base).replace("Two", "Two MINE"));
    const before = puts.length;
    fireEvent.click(ui.getByRole("button", { name: "Save note" }));
    await settle();
    const expected = ticked(their).replace("Two", "Two MINE");
    expect({
      status: said(),
      page: textOf(area),
      files: gardenFiles(server),
      alert: ui.queryByRole("alert"),
    }).toEqual({
      status: "Saved",
      page: expected,
      files: [["Garden.md", expected]],
      alert: null,
    });
    const saved = puts.length;
    expect(saved).toBeGreaterThan(before);
    await pass(120_000);
    await settle();
    expect(puts.length).toBe(saved);
  },
  120_000,
);

it.each([403, 404] as const)(
  "leaving_retries_once_and_joins_their_text_after_refusal_%i",
  async (status) => {
    const { ui, server, close, puts, said } = await setup({
      status,
      late: false,
      other: true,
      keep: true,
    });
    const before = puts.length;
    let shut: boolean | undefined;
    const closing = close().then((yes) => {
      shut = yes;
    });
    expect(await until(() => shut !== undefined)).toBe(true);
    await closing;
    await settle();
    const expected = ticked(their).replace("Two", "Two MINE");
    expect({
      shut,
      files: gardenFiles(server),
      alert: ui.queryByRole("alert"),
    }).toEqual({
      shut: true,
      files: [["Garden.md", expected]],
      alert: null,
    });
    expect(said()).not.toBe("Not saved");
    const saved = puts.length;
    expect(saved).toBeGreaterThan(before);
    await pass(120_000);
    await settle();
    expect(puts.length).toBe(saved);
  },
  120_000,
);

it.each([403, 404] as const)(
  "tick_only_rolls_back_without_not_saved_%i",
  async (status) => {
    const server = filled();
    server.files.set(GARDEN, { name: "Garden.md", parent: BOOK, text: base, version: 1 });
    let puts = 0;
    const { api } = server;
    server.api = {
      ...api,
      fetch: async (path, init = {}) => {
        if ((init.method ?? "GET").toUpperCase() === "PUT" && path.endsWith("/content")) {
          puts += 1;
          return denied(status);
        }
        return api.fetch(path, init);
      },
    };
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
    await pass(1000);
    fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
    await settle();
    expect({
      page: textOf(area),
      file: gardenFiles(server),
      status: app.el.querySelector(".said")?.textContent ?? "",
      alert: app.ui.queryByRole("alert"),
      toast: app.calls.toast.map(({ message }) => message),
    }).toEqual({
      page: base,
      file: [["Garden.md", base]],
      status: "",
      alert: null,
      toast: [`${reason(status)} Your tick was not saved.`],
    });
    expect(puts).toBe(1);
    await pass(120_000);
    await settle();
    expect(puts).toBe(1);
  },
  120_000,
);

for (const kind of ["space", "connection"] as const)
  it(`retries_${kind}_refusal_by_itself_and_saves`, async () => {
    const { ui, server, area, said } = await setup({
      status: kind === "space" ? 507 : undefined,
      offline: kind === "connection",
      late: true,
      other: false,
      keep: false,
    });
    const expected = ticked(base);
    expect({
      status: said(),
      page: textOf(area),
      files: gardenFiles(server),
      alert: ui.queryByRole("alert"),
    }).toEqual({
      status: "Saved",
      page: expected,
      files: [["Garden.md", expected]],
      alert: null,
    });
  }, 120_000);
