import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import "../src/notes/join.ts";
import { pathId } from "../src/api.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  BOOK,
  filled,
  type NotesServer,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { saveNow, textOf, write } from "./writing.ts";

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
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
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
  refusedCases.map(
    ([name, shape]) => [status, name, { ...shape, status }] as const,
  ),
);

it.each(refusalMatrix)(
  "refused_tick_%i_%s_stops_without_extra_writes",
  async (status, _name, c) => {
    const { ui, server, area, puts, calls, said } = await setup(c);
    const kept = c.keep
      ? ticked(base).replace("Two", "Two MINE")
      : ticked(base);
    const alert = ui.getByRole("alert").querySelector("p")?.textContent ?? "";
    expect({
      status: said(),
      page: textOf(area),
      file: gardenFiles(server),
      alert,
      reasonCount:
        [...calls.toast.map(({ message }) => message), alert]
          .join("|")
          .split(reason(status)).length - 1,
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
    expect(gardenFiles(server)).toEqual([
      ["Garden.md", c.other ? their : base],
    ]);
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
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: base,
      version: 1,
    });
    let puts = 0;
    const { api } = server;
    server.api = {
      ...api,
      fetch: async (path, init = {}) => {
        if (
          (init.method ?? "GET").toUpperCase() === "PUT" &&
          path.endsWith("/content")
        ) {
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

async function switchTo(
  ui: ReturnType<typeof openNotes>["ui"],
  name: string,
): Promise<HTMLElement> {
  fireEvent.click(ui.getByRole("treeitem", { name }));
  await pass(100);
  return ui.findByRole("textbox", { name: `Text of ${name}` });
}

type Handle = (
  server: NotesServer,
  method: string,
  path: string,
  init: RequestInit | undefined,
  go: () => Promise<Response>,
) => Promise<Response>;

async function pageOn(handle?: Handle) {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  if (handle) {
    const { api } = server;
    server.api = {
      ...api,
      fetch: (path, init = {}) =>
        handle(server, (init.method ?? "GET").toUpperCase(), path, init, () =>
          api.fetch(path, init),
        ),
    };
  }
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  return { ...app, server, area };
}

type DestroyMode = "before" | "held";
type DestroyResult = "saved" | "denied" | "offline";
async function destroyCase(
  mode: DestroyMode,
  result: DestroyResult,
  status = 403,
) {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  let down = true;
  let put = 0;
  let held = 0;
  let free = (): void => undefined;
  const wait = new Promise<void>((resolve) => {
    free = resolve;
  });
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      const isPut =
        (init.method ?? "GET").toUpperCase() === "PUT" &&
        path.endsWith("/content");
      if (!isPut) return api.fetch(path, init);
      put += 1;
      if (result === "saved") {
        if (put === 1) {
          const response = await api.fetch(path, init);
          if (mode === "held") {
            held += 1;
            await wait;
          }
          return response;
        }
        if (put === 2) return denied(status);
      } else {
        if (mode === "held" && put === 1) {
          held += 1;
          await wait;
        }
        if (result === "denied") return denied(status);
        if (down) throw new TypeError("Failed to fetch");
      }
      return api.fetch(path, init);
    },
  };
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  if (result === "saved") {
    const file = server.files.get(GARDEN);
    if (file) {
      file.text = their;
      file.version = 2;
    }
  }
  fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
  await pass(300);
  write(area, textOf(area).replace("Two", "Two MINE"));
  if (mode === "held") expect(await until(() => held > 0)).toBe(true);
  await switchTo(app.ui, "Backpack repair");
  if (mode === "held") free();
  await settle();
  return {
    ...app,
    server,
    puts: () => put,
    recover: () => {
      down = false;
    },
  };
}

const destroyMatrix = [403, 404].flatMap((status) =>
  (["before", "held"] as const).map((mode) => [status, mode] as const),
);

it.each(destroyMatrix)(
  "destroy_%i_%s_after_a_refused_tick_saves_typed_text_and_joins_theirs",
  async (status, mode) => {
    const { server, ui, puts } = await destroyCase(mode, "saved", status);
    const expected = ticked(their).replace("Two", "Two MINE");
    expect([
      gardenFiles(server),
      server.files.get(GARDEN)?.version,
      puts(),
      textOf(await switchTo(ui, "Garden")),
    ]).toEqual([[["Garden.md", expected]], 3, 4, expected]);
  },
);

it.each(destroyMatrix)(
  "destroy_%i_%s_under_denial_keeps_the_draft_and_says_unsaved",
  async (status, mode) => {
    const { server, ui, puts, calls } = await destroyCase(
      mode,
      "denied",
      status,
    );
    const draft = ticked(base).replace("Two", "Two MINE");
    const message = `Garden: ${reason(status)} Nothing was saved. Your text is still here.`;
    expect([gardenFiles(server), puts(), calls.toast.at(-1)?.message]).toEqual([
      [["Garden.md", base]],
      2,
      message,
    ]);
    const area = await switchTo(ui, "Garden");
    expect(textOf(area)).toBe(draft);
    await settle();
    expect([
      textOf(area),
      ui.getByRole("alert").querySelector("p")?.textContent,
    ]).toEqual([draft, message.slice("Garden: ".length)]);
  },
);

it.each(["before", "held"] as const)(
  "destroy_%s_without_an_answer_recovers_once_without_a_duplicate",
  async (mode) => {
    const { server, ui, puts, calls, recover } = await destroyCase(
      mode,
      "offline",
    );
    const draft = ticked(base).replace("Two", "Two MINE");
    expect([puts(), gardenFiles(server), calls.toast.at(-1)?.message]).toEqual([
      3,
      [["Garden.md", base]],
      "Garden: Stube didn't confirm the save. Your text is still here. Choose Save note to try again.",
    ]);
    recover();
    const area = await switchTo(ui, "Garden");
    expect(textOf(area)).toBe(draft);
    await settle();
    expect([
      textOf(area),
      gardenFiles(server),
      server.files.get(GARDEN)?.version,
    ]).toEqual([draft, [["Garden.md", draft]], 2]);
    const attempts = puts();
    expect(attempts).toBeGreaterThan(3);
    await pass(120_000);
    await settle();
    expect([puts(), server.files.get(GARDEN)?.version]).toEqual([attempts, 2]);
  },
  120_000,
);

it.each([403, 404] as const)(
  "destroy_while_a_quiet_keep_saves_preserves_latest_typing_%i",
  async (status) => {
    const server = filled();
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: base,
      version: 1,
    });
    let put = 0;
    let held = 0;
    let free = (): void => undefined;
    const wait = new Promise<void>((resolve) => {
      free = resolve;
    });
    const { api } = server;
    server.api = {
      ...api,
      fetch: async (path, init = {}) => {
        if (
          (init.method ?? "GET").toUpperCase() === "PUT" &&
          path.endsWith("/content")
        ) {
          put += 1;
          if (put === 1) {
            held += 1;
            await wait;
            return denied(status);
          }
        }
        return api.fetch(path, init);
      },
    };
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
    await pass(1000);
    fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
    await pass(300);
    write(area, textOf(area).replace("Two", "Two MINE"));
    await pass(5500);
    expect(held).toBe(1);
    write(area, textOf(area).replace("Middle", "Middle MINE"));
    await switchTo(app.ui, "Backpack repair");
    free();
    await settle();
    const expected = ticked(base)
      .replace("Two", "Two MINE")
      .replace("Middle", "Middle MINE");
    expect([
      gardenFiles(server),
      server.files.get(GARDEN)?.version,
      textOf(await switchTo(app.ui, "Garden")),
    ]).toEqual([[["Garden.md", expected]], 3, expected]);
    const attempts = put;
    await pass(120_000);
    await settle();
    expect(put).toBe(attempts);
  },
  120_000,
);

const BACKPACK = fileId(12);
const strap = "- [ ] Strap\n\nNew";
const strapped = "- [x] Strap\n\nNew";

async function twoNotes() {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  server.files.set(BACKPACK, {
    name: "Backpack repair.md",
    parent: BOOK,
    text: strap,
    version: 1,
  });
  let gardenHeld = 0;
  let backpackHeld = 0;
  let releaseGarden = (): void => undefined;
  let releaseBackpack = (): void => undefined;
  const garden = new Promise<void>((resolve) => {
    releaseGarden = resolve;
  });
  const backpack = new Promise<void>((resolve) => {
    releaseBackpack = resolve;
  });
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      if (
        (init.method ?? "GET").toUpperCase() === "PUT" &&
        path.endsWith("/content")
      ) {
        if (path.includes(pathId(GARDEN))) {
          gardenHeld += 1;
          await garden;
        } else if (path.includes(pathId(BACKPACK))) {
          backpackHeld += 1;
          await backpack;
        }
      }
      return api.fetch(path, init);
    },
  };
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await switchTo(app.ui, "Backpack repair");
  expect(await until(() => gardenHeld > 0)).toBe(true);
  await pass(1000);
  fireEvent.click(app.ui.getByRole("checkbox", { name: /Strap/ }));
  await pass(2100);
  expect(await until(() => backpackHeld > 0)).toBe(true);
  return { ...app, server, releaseGarden, releaseBackpack };
}

it("leaving_garden_keeps_backpack_tick_waiting_until_it_saves", async () => {
  const { server, releaseGarden, releaseBackpack } = await twoNotes();
  const waiting = (): boolean =>
    !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
  expect(waiting()).toBe(true);
  releaseGarden();
  await settle();
  expect([
    gardenFiles(server),
    server.files.get(BACKPACK)?.text,
    waiting(),
  ]).toEqual([[["Garden.md", base.replace("Two", "Two MINE")]], strap, true]);
  releaseBackpack();
  await settle();
  expect([server.files.get(BACKPACK)?.text, waiting()]).toEqual([
    strapped,
    false,
  ]);
});

it("closing_after_switching_back_waits_for_the_other_notes_tick", async () => {
  const { ui, server, close, releaseGarden, releaseBackpack } =
    await twoNotes();
  releaseGarden();
  await settle();
  await switchTo(ui, "Garden");
  let shut: boolean | undefined;
  const closing = close().then((yes) => {
    shut = yes;
  });
  await pass(300);
  expect(shut).toBeUndefined();
  releaseBackpack();
  expect(await until(() => shut !== undefined)).toBe(true);
  await closing;
  expect([shut, server.files.get(BACKPACK)?.text]).toEqual([true, strapped]);
});

it("quick_return_shows_the_other_notes_saved_tick", async () => {
  const { ui, server, releaseGarden, releaseBackpack } = await twoNotes();
  releaseGarden();
  await settle();
  await switchTo(ui, "Garden");
  await pass(100);
  fireEvent.click(ui.getByRole("treeitem", { name: "Backpack repair" }));
  await settle();
  releaseBackpack();
  await settle();
  const area = await ui.findByRole("textbox", {
    name: "Text of Backpack repair",
  });
  expect([textOf(area), server.files.get(BACKPACK)?.text]).toEqual([
    strapped,
    strapped,
  ]);
});

async function switchWithTick(refuse: (put: number) => Response | undefined) {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  let put = 0;
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      if (
        (init.method ?? "GET").toUpperCase() === "PUT" &&
        path.endsWith("/content")
      ) {
        put += 1;
        const refused = refuse(put);
        if (refused) return refused;
      }
      return api.fetch(path, init);
    },
  };
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
  await pass(300);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await switchTo(app.ui, "Backpack repair");
  await settle();
  return { ...app, server };
}

it.each([403, 507] as const)(
  "switch_saves_typed_text_with_tick_without_false_tick_toast_%i",
  async (status) => {
    const { server, calls } = await switchWithTick((put) =>
      put === 1 ? denied(status) : undefined,
    );
    const expected = ticked(base).replace("Two", "Two MINE");
    expect([
      gardenFiles(server),
      server.files.get(GARDEN)?.version,
      calls.toast.map(({ message }) => message),
    ]).toEqual([[["Garden.md", expected]], 2, []]);
  },
);

it("switch_persistent_denial_gives_one_named_warning", async () => {
  const { server, calls } = await switchWithTick(() => denied(403));
  expect([
    gardenFiles(server),
    calls.toast.map(({ message }) => message),
  ]).toEqual([
    [["Garden.md", base]],
    [`Garden: ${reason(403)} Nothing was saved. Your text is still here.`],
  ]);
});

it("v4b_lost_read_after_412_saves_typed_text_by_itself", async () => {
  let reads = 0;
  const { ui, area, server, el } = await pageOn(
    async (_server, method, path, _init, go) => {
      const response = await go();
      if (method === "GET" && path.endsWith("/content") && ++reads === 3) {
        throw new TypeError("Failed to fetch");
      }
      return response;
    },
  );
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = their;
    file.version = 2;
  }
  fireEvent.click(ui.getByRole("checkbox", { name: /Milk/ }));
  await pass(300);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await settle();
  expect([
    gardenFiles(server)[0]?.[1],
    el.querySelector(".said")?.textContent,
  ]).toEqual([ticked(their).replace("Two", "Two MINE"), "Saved"]);
});

it("v5_keeps_changing_during_the_tick_saves_typed_text_by_itself", async () => {
  let twists = 0;
  const { ui, area, server, el } = await pageOn(
    async (server, method, path, _init, go) => {
      if (method === "PUT" && path.endsWith("/content") && twists++ < 4) {
        const file = server.files.get(GARDEN);
        if (file) file.version += 1;
      }
      return go();
    },
  );
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = their;
    file.version = 2;
  }
  fireEvent.click(ui.getByRole("checkbox", { name: /Milk/ }));
  await pass(300);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await settle();
  expect([
    gardenFiles(server)[0]?.[1],
    el.querySelector(".said")?.textContent,
  ]).toEqual([ticked(their).replace("Two", "Two MINE"), "Saved"]);
});

it("v6_successful_tick_clears_old_refusal_for_later_typing", async () => {
  let refused = true;
  const { ui, area, server, el } = await pageOn(
    async (_server, method, path, _init, go) => {
      if (method === "PUT" && path.endsWith("/content") && refused) {
        refused = false;
        return denied(403);
      }
      return go();
    },
  );
  const milk = () => ui.getByRole("checkbox", { name: /Milk/ });
  fireEvent.click(milk());
  await pass(300);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await settle();
  expect(el.querySelector(".said")?.textContent).toBe("Not saved");
  write(area, base);
  await pass(200);
  fireEvent.click(milk());
  await settle();
  expect([ui.queryByRole("alert"), gardenFiles(server)]).toEqual([
    null,
    [["Garden.md", ticked(base)]],
  ]);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await settle();
  expect([el.querySelector(".said")?.textContent, gardenFiles(server)]).toEqual(
    ["Saved", [["Garden.md", ticked(base).replace("Two", "Two MINE")]]],
  );
});

it.each(["stay", "leave"] as const)(
  "failed_tick_renewal_does_not_save_old_typed_text_after_revert_%s",
  async (mode) => {
    let reads = 0;
    let third = 0;
    let puts = 0;
    let release = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const server = filled();
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: base,
      version: 1,
    });
    const { api } = server;
    server.api = {
      ...api,
      fetch: async (path, init = {}) => {
        const method = (init.method ?? "GET").toUpperCase();
        if (method === "PUT" && path.endsWith("/content")) puts += 1;
        if (method === "GET" && path.endsWith("/content")) {
          reads += 1;
          if (reads === 3) {
            third += 1;
            await gate;
            throw new TypeError("Failed to fetch");
          }
        }
        return api.fetch(path, init);
      },
    };
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
    await pass(1000);
    const file = server.files.get(GARDEN);
    if (file) file.version = 2;
    fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
    await pass(300);
    write(area, textOf(area).replace("Two", "Two MINE"));
    saveNow(area);
    expect(await until(() => third > 0)).toBe(true);
    write(area, base);
    if (mode === "leave") await switchTo(app.ui, "Backpack repair");
    release();
    await settle();
    await pass(120_000);
    await settle();
    const shown =
      mode === "leave"
        ? textOf(await switchTo(app.ui, "Garden"))
        : textOf(area);
    expect([
      shown,
      gardenFiles(server),
      server.files.get(GARDEN)?.version,
      puts,
    ]).toEqual([base, [["Garden.md", base]], 2, 1]);
  },
);

for (const external of ["same", "other"] as const) {
  for (const leave of [false, true]) {
    it(`successful_tick_renewal_keeps_other_edit_after_undo_${external}_${leave ? "leave" : "stay"}`, async () => {
      let reads = 0;
      let third = 0;
      let release = (): void => undefined;
      const gate = new Promise<void>((resolve) => {
        release = resolve;
      });
      const server = filled();
      server.files.set(GARDEN, {
        name: "Garden.md",
        parent: BOOK,
        text: base,
        version: 1,
      });
      const changed =
        external === "same" ? base.replace("Two", "Two THEIRS") : their;
      const { api } = server;
      server.api = {
        ...api,
        fetch: async (path, init = {}) => {
          if (
            (init.method ?? "GET").toUpperCase() === "GET" &&
            path.endsWith("/content")
          ) {
            reads += 1;
            if (reads === 3) {
              third += 1;
              const response = await api.fetch(path, init);
              await gate;
              return response;
            }
          }
          return api.fetch(path, init);
        },
      };
      const app = openNotes(server, notePath(GARDEN));
      cleanup.push(() => app.unmount());
      const area = await app.ui.findByRole("textbox", {
        name: "Text of Garden",
      });
      await pass(1000);
      const file = server.files.get(GARDEN);
      if (file) {
        file.text = changed;
        file.version = 2;
      }
      fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
      await pass(300);
      const before = textOf(area);
      write(area, before.replace("Two", "Two MINE"));
      saveNow(area);
      expect(await until(() => third > 0)).toBe(true);
      write(area, before);
      if (leave) await switchTo(app.ui, "Backpack repair");
      release();
      await settle();
      await pass(120_000);
      await settle();
      const expected = ticked(changed);
      const shown = leave
        ? textOf(await switchTo(app.ui, "Garden"))
        : textOf(area);
      expect([
        shown,
        gardenFiles(server),
        server.writes.some(({ text }) => text.includes("Two MINE")),
      ]).toEqual([expected, [["Garden.md", expected]], false]);
    });
  }
}

async function refusedUndo(status: number, withTick: boolean) {
  let no = true;
  const app = await pageOn(async (_server, method, path, _init, go) =>
    no && method === "PUT" && path.endsWith("/content") ? denied(status) : go(),
  );
  if (withTick) {
    fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
    await pass(300);
  }
  write(app.area, textOf(app.area).replace("Two", "Two MINE"));
  saveNow(app.area);
  await settle();
  write(app.area, base);
  await settle();
  no = false;
  return app;
}

it.each(
  [403, 404].flatMap((status) =>
    [false, true].flatMap((withTick) =>
      (["reopen", "close"] as const).map(
        (end) => [status, withTick, end] as const,
      ),
    ),
  ),
)(
  "undoing_refused_edit_%i_tick=%s_keeps_saved_text_on_%s",
  async (status, withTick, end) => {
    const app = await refusedUndo(status, withTick);
    if (end === "reopen") {
      await switchTo(app.ui, "Backpack repair");
      await settle();
      const reopened = await switchTo(app.ui, "Garden");
      await settle();
      expect([textOf(reopened), gardenFiles(app.server)]).toEqual([
        base,
        [["Garden.md", base]],
      ]);
      return;
    }
    let shut: boolean | undefined;
    const closing = app.close().then((yes) => {
      shut = yes;
    });
    expect(await until(() => shut !== undefined)).toBe(true);
    await closing;
    await settle();
    expect([shut, gardenFiles(app.server)]).toEqual([
      true,
      [["Garden.md", base]],
    ]);
  },
  120_000,
);

it("opening_and_leaving_before_ready_keeps_the_refused_draft", async () => {
  const app = await pageOn(async (_server, method, path, _init, go) =>
    method === "PUT" && path.endsWith("/content") ? denied(403) : go(),
  );
  const draft = base.replace("Two", "Two MINE");
  write(app.area, draft);
  saveNow(app.area);
  await settle();
  await switchTo(app.ui, "Backpack repair");
  await settle();
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Garden" }));
  await Promise.resolve();
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Backpack repair" }));
  await settle();
  const reopened = await switchTo(app.ui, "Garden");
  expect([textOf(reopened), gardenFiles(app.server)]).toEqual([
    draft,
    [["Garden.md", base]],
  ]);
});

it("typing_after_undoing_refused_edit_saves_only_the_new_text", async () => {
  const app = await refusedUndo(403, true);
  const later = base.replace("One", "One NEW");
  write(app.area, later);
  saveNow(app.area);
  await settle();
  expect(gardenFiles(app.server)).toEqual([["Garden.md", later]]);
});

it("lost_answer_after_landing_then_undo_and_retype_saves_one_text", async () => {
  let down = true;
  const { area, server, ui } = await pageOn(
    async (_server, method, path, _init, go) => {
      if (down && method === "PUT" && path.endsWith("/content")) {
        await go();
        throw new TypeError("Failed to fetch");
      }
      return go();
    },
  );
  const typed = base.replace("Two", "Two MINE");
  write(area, typed);
  saveNow(area);
  expect(await until(() => server.files.get(GARDEN)?.text === typed)).toBe(
    true,
  );
  await pass(500);
  write(area, base);
  await pass(500);
  down = false;
  const later = base.replace("Two", "Two OTHER");
  write(area, later);
  saveNow(area);
  await settle();
  await pass(120_000);
  await settle();
  expect([
    gardenFiles(server),
    server.files.get(GARDEN)?.version,
    ui.queryByRole("alert"),
  ]).toEqual([[["Garden.md", later]], 3, null]);
});

for (const end of ["close", "reopen"] as const) {
  for (const undo of [true, false]) {
    it(`refused_new_note_reload_${undo ? "undo" : "keep"}_${end}`, async () => {
      const server = filled();
      let refuse = false;
      let refused = 0;
      const { api } = server;
      server.api = {
        ...api,
        fetch: async (path, init = {}) => {
          if (
            refuse &&
            (init.method ?? "GET").toUpperCase() === "PUT" &&
            path.endsWith("/content")
          ) {
            refused += 1;
            return denied(403);
          }
          return api.fetch(path, init);
        },
      };
      const app = openNotes(server, "/");
      cleanup.push(() => app.unmount());
      await app.ui.findByRole("tree");
      fireEvent.click(app.ui.getByRole("button", { name: "New note" }));
      const area = await app.ui.findByRole("textbox", {
        name: "Text of the new note",
      });
      write(area, "Shopping\n\n- [ ] Milk\n\nTwo");
      saveNow(area);
      await settle();
      const file = [...server.files.values()].find(
        ({ name }) => name === "Shopping.md",
      );
      if (!file) throw new Error("no Shopping.md");
      file.text += "\n\nTHEIRS";
      file.version += 1;
      const here = (): HTMLElement =>
        app.ui.getByRole("textbox", { name: /^Text of/ });
      expect(await until(() => textOf(here()).includes("THEIRS"))).toBe(true);
      await settle();
      refuse = true;
      const loaded = textOf(here());
      fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
      await pass(300);
      write(here(), textOf(here()).replace("Two", "Two MINE"));
      saveNow(here());
      await settle();
      if (undo) {
        write(here(), loaded);
        await settle();
      }
      refuse = false;
      const expected = undo
        ? loaded
        : ticked(loaded).replace("Two", "Two MINE");
      expect(refused).toBe(1);
      expect(
        !window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
      ).toBe(!undo);
      if (end === "close") {
        let shut: boolean | undefined;
        const closing = app.close().then((yes) => {
          shut = yes;
        });
        expect(await until(() => shut !== undefined)).toBe(true);
        await closing;
        await settle();
        expect(shut).toBe(true);
      } else {
        await switchTo(app.ui, "Backpack repair");
        await settle();
        await switchTo(app.ui, "Shopping");
        await settle();
        expect(textOf(here())).toBe(expected);
      }
      expect(
        [...server.files.values()]
          .filter(({ name }) => name.startsWith("Shopping"))
          .map(({ name, text }) => [name, text]),
      ).toEqual([["Shopping.md", expected]]);
    }, 120_000);
  }
}

it("v7_typed_and_taken_back_with_a_refused_tick_uses_the_tick_toast", async () => {
  let refused = true;
  const { ui, area, server, el, calls } = await pageOn(
    async (_server, method, path, _init, go) => {
      if (method === "PUT" && path.endsWith("/content") && refused) {
        refused = false;
        return denied(403);
      }
      return go();
    },
  );
  fireEvent.click(ui.getByRole("checkbox", { name: /Milk/ }));
  await pass(300);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await pass(300);
  write(area, base);
  await settle();
  expect([
    textOf(area),
    gardenFiles(server),
    el.querySelector(".said")?.textContent,
    ui.queryByRole("alert"),
    calls.toast.at(-1)?.message,
  ]).toEqual([
    base,
    [["Garden.md", base]],
    "",
    null,
    `${reason(403)} Your tick was not saved.`,
  ]);
});
