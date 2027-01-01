import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it } from "vitest";
import "../src/notes/join.ts";
import { parseInPage } from "./parse-in-page.ts";
import {
  BASE,
  GARDEN,
  MINE,
  MINE_OTHER_LINE,
  OTHER_LINE,
  SAME_LINE,
  TICKED,
  cleanupAll,
  expectUndoWarning,
  fakeTimers,
  garden,
  gardenFiles,
  gardenWrites,
  gate,
  idle,
  open,
  pass,
  reason,
  script,
  settleAuto,
  switchTo,
  until,
  warnings,
  writeLines,
} from "./notes-unsettled.ts";
import { saveNow, textOf, write } from "./writing.ts";

beforeAll(parseInPage);
beforeEach(fakeTimers);
afterEach(cleanupAll);

type Server = ReturnType<typeof garden>;
const ver = (server: Server): number | undefined =>
  server.files.get(GARDEN)?.version;
const expectSaved = (server: Server, text: string, expected: number): void => {
  expect([gardenFiles(server), ver(server)]).toEqual([
    [["Garden.md", text]],
    expected,
  ]);
};
const expectEnd = (
  server: Server,
  app: Awaited<ReturnType<typeof open>> & { put: { attempts: number } },
  page: string,
  expectedVersion: number,
  expectedAttempts: number,
  expectedWrites: string[],
): void => {
  expectSaved(server, page, expectedVersion);
  expect([
    textOf(app.ui.getByRole("textbox", { name: "Text of Garden" })),
    app.put.attempts,
    writeLines(server),
  ]).toEqual([page, expectedAttempts, expectedWrites]);
};

async function beginLost(
  server: Server,
  steps: Parameters<typeof script>[1],
  extra?: Parameters<typeof script>[2],
) {
  const put = script(server, steps, extra);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(await until(() => put.attempts >= 1)).toBe(true);
  await idle(40);
  return { ...app, put };
}
function recordUploads(server: Server): string[] {
  const texts: string[] = [];
  const { api } = server;
  const fetch = api.fetch.bind(api);
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      const method = (init.method ?? "GET").toUpperCase();
      if (
        method === "PATCH" &&
        path.startsWith("/api/v1/uploads/") &&
        init.body
      ) {
        try {
          texts.push(await (init.body as Blob).text());
        } catch {
          // Not a text we need to read.
        }
      }
      return fetch(path, init);
    },
  };
  return texts;
}

it.each(["stay", "reopen", "close", "close_reopen"] as const)(
  "lost_after_landing_undo_%s_uses_same_replay_key_once",
  async (mode) => {
    const server = garden();
    const app = await beginLost(server, ["lost", "ok", "ok"]);
    expect(server.files.get(GARDEN)?.text).toBe(MINE);
    write(app.area, BASE);
    if (mode === "stay") {
      expect([
        app.el.querySelector(".said")?.textContent,
        !window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
      ]).toEqual(["Not saved: no connection", true]);
      await settleAuto();
    } else if (mode === "reopen") {
      await switchTo(app.ui, "Backpack repair");
    } else {
      if (mode === "close_reopen") await switchTo(app.ui, "Backpack repair");
      let shut: boolean | undefined;
      const closing = app.close().then((yes) => {
        shut = yes;
      });
      expect(await until(() => shut !== undefined, 80, 20)).toBe(true);
      await closing;
      expect(shut).toBe(true);
    }
    expect(await until(() => ver(server) === 3 && app.put.attempts === 3)).toBe(
      true,
    );
    if (mode === "reopen" || mode === "close_reopen")
      expect(textOf(await switchTo(app.ui, "Garden"))).toBe(BASE);
    if (mode === "stay") expect(textOf(app.area)).toBe(BASE);
    await pass(120_000);
    await idle(30);
    const written = gardenWrites(server);
    if (mode !== "close")
      expectEnd(server, app, BASE, 3, 3, [
        '"1" MINE write',
        '"1" MINE replay',
        '"2" BASE write',
      ]);
    else
      expect([app.put.attempts, writeLines(server)]).toEqual([
        3,
        ['"1" MINE write', '"1" MINE replay', '"2" BASE write'],
      ]);
    expect([
      written[0]?.key === written[1]?.key,
      written[2]?.key !== written[1]?.key,
    ]).toEqual([true, true]);
  },
  120_000,
);

it("lost_before_landing_undo_ends_as_original_without_copy", async () => {
  const server = garden();
  const app = await beginLost(server, ["drop", "ok", "ok"]);
  write(app.area, BASE);
  await settleAuto();
  expect(await until(() => ver(server) === 3 && app.put.attempts === 3)).toBe(
    true,
  );
  await pass(120_000);
  await idle(30);
  expectEnd(server, app, BASE, 3, 3, ['"1" MINE write', '"2" BASE write']);
});

it.each(["stay", "leave", "close"] as const)(
  "lost_before_landing_undo_with_same_line_edit_%s_makes_no_copy_and_shows_theirs",
  async (mode) => {
    const server = garden();
    const app = await beginLost(server, ["drop", "ok"]);
    const file = server.files.get(GARDEN);
    if (file) {
      file.text = SAME_LINE;
      file.version = 2;
    }
    write(app.area, BASE);
    if (mode === "stay") {
      await settleAuto();
      document.dispatchEvent(new Event("visibilitychange"));
      expect(await until(() => textOf(app.area) === SAME_LINE, 100, 100)).toBe(
        true,
      );
    } else if (mode === "leave") {
      await switchTo(app.ui, "Backpack repair");
      expect(await until(() => app.put.attempts === 2)).toBe(true);
      await idle(60);
      expect(textOf(await switchTo(app.ui, "Garden"))).toBe(SAME_LINE);
    } else {
      let shut: boolean | undefined;
      const closing = app.close().then((yes) => {
        shut = yes;
      });
      expect(await until(() => shut !== undefined, 100, 50)).toBe(true);
      await closing;
      await idle(60);
      expect(shut).toBe(true);
    }
    await pass(120_000);
    await idle(30);
    expectSaved(server, SAME_LINE, 2);
    expect([
      app.put.attempts,
      writeLines(server),
      server.writes.filter(({ method }) => method === "POST"),
    ]).toEqual([2, ['"1" MINE write'], []]);
  },
  120_000,
);

it("lost_before_landing_undo_reopen_never_shows_withdrawn_text", async () => {
  const server = garden();
  const app = await beginLost(server, ["drop", "ok"]);
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = SAME_LINE;
    file.version = 2;
  }
  write(app.area, BASE);
  await switchTo(app.ui, "Backpack repair");
  expect(await until(() => app.put.attempts === 2)).toBe(true);
  await idle(60);
  const seen: string[] = [];
  const observer = new MutationObserver(() => {
    const box = app.ui.queryByRole("textbox", { name: "Text of Garden" });
    if (box) seen.push(textOf(box));
  });
  observer.observe(app.el, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
  });
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Garden" }));
  const back = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await idle(80);
  observer.disconnect();
  expect(textOf(back)).toBe(SAME_LINE);
  expect(seen).not.toContain(BASE);
  expect(seen).not.toContain(MINE);
  await pass(120_000);
  await idle(30);
  expectSaved(server, SAME_LINE, 2);
  expect(app.put.attempts).toBe(2);
  expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
});

it("lost_after_landing_undo_keeps_other_line_edit", async () => {
  const server = garden();
  const app = await beginLost(server, ["lost", "ok", "ok", "ok"]);
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = MINE_OTHER_LINE;
    file.version = 3;
  }
  write(app.area, BASE);
  await settleAuto();
  expect(await until(() => textOf(app.area) === OTHER_LINE, 100, 100)).toBe(
    true,
  );
  await pass(120_000);
  await idle(30);
  const written = gardenWrites(server);
  expect([written[0]?.key === written[1]?.key, written[1]?.replay]).toEqual([
    true,
    true,
  ]);
  expectEnd(server, app, OTHER_LINE, 4, 4, [
    '"1" MINE write',
    '"1" MINE replay',
    '"2" BASE write',
    '"3" OTHER write',
  ]);
});

it.each(
  ([403, 404] as const).flatMap((status) =>
    ([true, false] as const).map((landed) => [status, landed] as const),
  ),
)(
  "refused_undo_%i_after_lost_landed=%s_warns_once_and_shows_file",
  async (status, landed) => {
    const server = garden();
    const app = await beginLost(
      server,
      landed ? ["lost", "ok", status] : ["drop", status],
    );
    write(app.area, BASE);
    const expected = landed ? MINE : BASE;
    const expectedAttempts = landed ? 3 : 2;
    await settleAuto();
    expect(
      await until(() => app.put.attempts === expectedAttempts, 80, 50),
    ).toBe(true);
    await idle(80);
    expect(await until(() => textOf(app.area) === expected, 80, 100)).toBe(
      true,
    );
    expectUndoWarning(app, status);
    await pass(120_000);
    await idle(30);
    expect(app.put.attempts).toBe(expectedAttempts);
    await switchTo(app.ui, "Backpack repair");
    await idle(60);
    await switchTo(app.ui, "Garden");
    await idle(60);
    expectUndoWarning(app, status);
    expectEnd(
      server,
      app,
      expected,
      landed ? 2 : 1,
      expectedAttempts,
      landed ? ['"1" MINE write', '"1" MINE replay'] : [],
    );
  },
  120_000,
);

it.each([403, 404] as const)(
  "refused_undo_after_lost_replay_next_save_uses_accepted_base_%i",
  async (status) => {
    const server = garden();
    const app = await beginLost(server, ["lost", "ok", status, "ok"]);
    write(app.area, BASE);
    await settleAuto();
    expect(
      await until(() => app.put.attempts === 3 && textOf(app.area) === MINE),
    ).toBe(true);
    expectUndoWarning(app, status);
    const newer = MINE.replace("Tail", "Tail NEW");
    write(app.area, newer);
    saveNow(app.area);
    expect(
      await until(
        () =>
          app.put.attempts === 4 && server.files.get(GARDEN)?.text === newer,
      ),
    ).toBe(true);
    await pass(120_000);
    await idle(30);
    const written = gardenWrites(server);
    expectSaved(server, newer, 3);
    expect(written.at(-1)).toMatchObject({
      ifMatch: '"2"',
      text: newer,
      replay: false,
    });
    expect(textOf(app.area)).toBe(newer);
  },
  120_000,
);

it.each(
  ([true, false] as const).flatMap((landed) =>
    (["stay", "leave"] as const).map((mode) => [landed, mode] as const),
  ),
)(
  "undo_own_lost_answer_after_replay_landed=%s_%s_replays_its_key",
  async (landed, mode) => {
    const server = garden();
    const steps: Parameters<typeof script>[1] = landed
      ? ["lost", "ok", "lost", "ok"]
      : ["lost", "ok", "drop", "ok"];
    const app = await beginLost(server, steps);
    write(app.area, BASE);
    if (mode === "stay") {
      await settleAuto();
      expect(await until(() => app.put.attempts >= 3)).toBe(true);
      await idle(60);
      await settleAuto();
    } else {
      await switchTo(app.ui, "Backpack repair");
      expect(await until(() => app.put.attempts >= 3)).toBe(true);
      await idle(60);
      await switchTo(app.ui, "Garden");
      await settleAuto();
    }
    expect(
      await until(() => app.put.attempts === 4 && ver(server) === 3, 80, 100),
    ).toBe(true);
    await idle(60);
    await pass(120_000);
    await idle(30);
    const written = gardenWrites(server);
    expectEnd(
      server,
      app,
      BASE,
      3,
      4,
      landed
        ? [
            '"1" MINE write',
            '"1" MINE replay',
            '"2" BASE write',
            '"2" BASE replay',
          ]
        : ['"1" MINE write', '"1" MINE replay', '"2" BASE write'],
    );
    expect([
      written[0]?.key === written[1]?.key,
      landed && written[2]?.key === written[3]?.key,
    ]).toEqual([true, landed]);
  },
  120_000,
);

it("never_landed_conflict_undo_new_typing_autosave_forgets_withdrawn_words", async () => {
  const server = garden();
  const held = gate();
  const put = script(server, [
    "drop",
    { hold: held, then: "ok" },
    "ok",
    "ok",
    "ok",
  ]);
  const uploads = recordUploads(server);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(await until(() => put.attempts === 1)).toBe(true);
  await idle(40);
  const file = server.files.get(GARDEN);
  if (!file) throw new Error("no Garden");
  file.text = OTHER_LINE;
  file.version = 2;
  write(app.area, BASE);
  saveNow(app.area);
  await held.entered;
  const newer = BASE.replace("Tail", "Tail NEW");
  write(app.area, newer);
  held.release();
  const why = "Someone else changed this note, so their text stays.";
  expect(await until(() => warnings(app).includes(why), 100, 100)).toBe(true);
  expect(textOf(app.area)).toBe(newer);
  const after = gardenWrites(server).length;
  await settleAuto();
  const both = newer.replace("One", "One THEIRS");
  expect(
    await until(
      () =>
        server.files.get(GARDEN)?.text === both &&
        server.files.get(GARDEN)?.version === 3,
      100,
      100,
    ),
  ).toBe(true);
  await idle(60);
  await pass(120_000);
  await idle(30);
  const following = gardenWrites(server).slice(after);
  expect(following.length).toBeGreaterThan(0);
  expect(
    following.every(({ text }) => !text.includes("MINE") && text !== BASE),
  ).toBe(true);
  expect(gardenFiles(server)).toEqual([["Garden.md", both]]);
  expect(server.files.get(GARDEN)?.version).toBe(3);
  expect(
    (server.earlier.get(GARDEN) ?? []).some(({ text }) =>
      text.includes("MINE"),
    ),
  ).toBe(false);
  expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
  expect(uploads.slice(0, 2)).toEqual([MINE, MINE]);
  expect(
    uploads.slice(2).every((text) => !text.includes("MINE") && text !== BASE),
  ).toBe(true);
  expect(uploads.at(-1)).toBe(both);
}, 120_000);

it.each([403, 404] as const)(
  "lost_replay_accepted_then_refused_%i_queued_new_typing_forgets_withdrawn_words",
  async (status) => {
    const server = garden();
    const held = gate();
    const put = script(server, [
      "lost",
      "ok",
      { hold: held, then: status },
      "ok",
      "ok",
      "ok",
    ]);
    const uploads = recordUploads(server);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    expect(await until(() => put.attempts === 1)).toBe(true);
    await idle(40);
    write(app.area, BASE);
    saveNow(app.area);
    await held.entered;
    const newer = BASE.replace("Tail", "Tail NEW");
    write(app.area, newer);
    saveNow(app.area);
    held.release();
    expect(
      await until(() => warnings(app).includes(reason(status)), 100, 100),
    ).toBe(true);
    expect(textOf(app.area)).toBe(newer);
    expect(
      await until(
        () =>
          server.files.get(GARDEN)?.text === newer &&
          server.files.get(GARDEN)?.version === 3,
        100,
        100,
      ),
    ).toBe(true);
    await idle(60);
    await pass(120_000);
    await idle(30);
    const writes = gardenWrites(server);
    expect(
      writes.map(({ ifMatch, text, replay }) => ({ ifMatch, text, replay })),
    ).toEqual([
      { ifMatch: '"1"', text: MINE, replay: false },
      { ifMatch: '"1"', text: MINE, replay: true },
      { ifMatch: '"2"', text: newer, replay: false },
    ]);
    expect(
      writes
        .slice(2)
        .every(({ text }) => !text.includes("MINE") && text !== BASE),
    ).toBe(true);
    expect(gardenFiles(server)).toEqual([["Garden.md", newer]]);
    expect(server.files.get(GARDEN)?.version).toBe(3);
    expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
    expect(put.attempts).toBe(4);
    expect(uploads.slice(0, 3)).toEqual([MINE, MINE, BASE]);
    expect(uploads.slice(3)).toEqual([newer]);
  },
  120_000,
);

it.each([403, 404] as const)(
  "lost_replay_accepted_then_refused_%i_typed_new_typing_forgets_withdrawn_words",
  async (status) => {
    const server = garden();
    const held = gate();
    const put = script(server, [
      "lost",
      "ok",
      { hold: held, then: status },
      "ok",
      "ok",
    ]);
    const uploads = recordUploads(server);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    expect(await until(() => put.attempts === 1)).toBe(true);
    await idle(40);
    write(app.area, BASE);
    saveNow(app.area);
    await held.entered;
    const newer = BASE.replace("Tail", "Tail NEW");
    write(app.area, newer);
    held.release();
    expect(
      await until(() => warnings(app).includes(reason(status)), 100, 100),
    ).toBe(true);
    expect(textOf(app.area)).toBe(newer);
    await settleAuto();
    expect(
      await until(
        () =>
          server.files.get(GARDEN)?.text === newer &&
          server.files.get(GARDEN)?.version === 3,
        100,
        100,
      ),
    ).toBe(true);
    await idle(60);
    await pass(120_000);
    await idle(30);
    const writes = gardenWrites(server);
    expect(
      writes.map(({ ifMatch, text, replay }) => ({ ifMatch, text, replay })),
    ).toEqual([
      { ifMatch: '"1"', text: MINE, replay: false },
      { ifMatch: '"1"', text: MINE, replay: true },
      { ifMatch: '"2"', text: newer, replay: false },
    ]);
    expect(gardenFiles(server)).toEqual([["Garden.md", newer]]);
    expect(server.files.get(GARDEN)?.version).toBe(3);
    expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
    expect(put.attempts).toBe(4);
    expect(uploads.slice(0, 3)).toEqual([MINE, MINE, BASE]);
    expect(uploads.slice(3)).toEqual([newer]);
  },
  120_000,
);

it("never_landed_same_line_conflict_undo_new_typing_autosave_keeps_clean_copy", async () => {
  const server = garden();
  const held = gate();
  const put = script(server, [
    "drop",
    { hold: held, then: "ok" },
    "ok",
    "ok",
    "ok",
  ]);
  const uploads = recordUploads(server);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(await until(() => put.attempts === 1)).toBe(true);
  await idle(40);
  const file = server.files.get(GARDEN);
  if (!file) throw new Error("no Garden");
  file.text = SAME_LINE;
  file.version = 2;
  write(app.area, BASE);
  saveNow(app.area);
  await held.entered;
  const newer = BASE.replace("Two", "Two NEW");
  write(app.area, newer);
  held.release();
  const why = "Someone else changed this note, so their text stays.";
  expect(await until(() => warnings(app).includes(why), 100, 100)).toBe(true);
  expect(textOf(app.area)).toBe(newer);
  const after = gardenWrites(server).length;
  await settleAuto();
  expect(
    await until(
      () => gardenFiles(server).some(([name]) => name === "Garden (1).md"),
      100,
      100,
    ),
  ).toBe(true);
  await idle(60);
  await pass(120_000);
  await idle(30);
  const following = gardenWrites(server).slice(after);
  expect(following.length).toBeGreaterThan(0);
  expect(
    following.every(({ text }) => !text.includes("MINE") && text !== BASE),
  ).toBe(true);
  expect(gardenFiles(server)).toEqual([
    ["Garden (1).md", newer],
    ["Garden.md", SAME_LINE],
  ]);
  expect(server.files.get(GARDEN)?.version).toBe(2);
  expect(
    (server.earlier.get(GARDEN) ?? []).some(({ text }) =>
      text.includes("MINE"),
    ),
  ).toBe(false);
  expect(
    server.writes
      .filter(({ method }) => method === "POST")
      .map(({ text }) => text),
  ).toEqual([newer]);
  expect(uploads.slice(0, 2)).toEqual([MINE, MINE]);
  expect(
    uploads.slice(2).every((text) => !text.includes("MINE") && text !== BASE),
  ).toBe(true);
}, 120_000);

it.each([
  [403, "typed"],
  [404, "typed"],
  [403, "queued"],
  [404, "queued"],
  [403, "left"],
  [404, "left"],
] as const)(
  "never_landed_refused_%i_%s_new_typing_forgets_withdrawn_words",
  async (status, mode) => {
    const server = garden();
    const held = gate();
    const put = script(server, [
      "drop",
      { hold: held, then: status },
      "ok",
      "ok",
      "ok",
    ]);
    const uploads = recordUploads(server);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    expect(await until(() => put.attempts === 1)).toBe(true);
    await idle(40);
    write(app.area, BASE);
    saveNow(app.area);
    await held.entered;
    const newer = BASE.replace("Two", "Two NEW");
    write(app.area, newer);
    if (mode === "queued") saveNow(app.area);
    if (mode === "left") await switchTo(app.ui, "Backpack repair");
    held.release();
    expect(
      await until(() => warnings(app).includes(reason(status)), 100, 100),
    ).toBe(true);
    if (mode !== "left") expect(textOf(app.area)).toBe(newer);
    if (mode === "typed") await settleAuto();
    expect(
      await until(
        () =>
          server.files.get(GARDEN)?.text === newer &&
          server.files.get(GARDEN)?.version === 2,
        100,
        100,
      ),
    ).toBe(true);
    await idle(60);
    await pass(120_000);
    await idle(30);
    expect(gardenFiles(server)).toEqual([["Garden.md", newer]]);
    expect(server.files.get(GARDEN)?.version).toBe(2);
    expect(gardenWrites(server).every(({ text }) => text === newer)).toBe(true);
    expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
    expect(uploads.slice(0, 2)).toEqual([MINE, MINE]);
    expect(
      uploads.slice(2).every((text) => !text.includes("MINE") && text !== BASE),
    ).toBe(true);
    expect(uploads.at(-1)).toBe(newer);
  },
  120_000,
);

it.each(["typed", "queued", "left"] as const)(
  "lost_replay_accepted_then_refused_alone_%s_new_typing_keeps_clean_copy",
  async (mode) => {
    const server = garden();
    const held = gate();
    const put = script(server, [
      "lost",
      "ok",
      { hold: held, then: "ok" },
      "ok",
      "ok",
      "ok",
    ]);
    const uploads = recordUploads(server);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    expect(await until(() => put.attempts === 1)).toBe(true);
    await idle(40);
    write(app.area, BASE);
    saveNow(app.area);
    await held.entered;
    const file = server.files.get(GARDEN);
    if (!file) throw new Error("no Garden");
    file.text = SAME_LINE;
    file.version = 3;
    const newer = BASE.replace("Two", "Two NEW");
    write(app.area, newer);
    if (mode === "queued") saveNow(app.area);
    if (mode === "left") await switchTo(app.ui, "Backpack repair");
    held.release();
    const why = "Someone else changed this note, so their text stays.";
    expect(await until(() => warnings(app).includes(why), 100, 100)).toBe(true);
    if (mode === "typed") await settleAuto();
    expect(
      await until(
        () => gardenFiles(server).some(([name]) => name === "Garden (1).md"),
        100,
        100,
      ),
    ).toBe(true);
    await idle(60);
    await pass(120_000);
    await idle(30);
    expect(gardenFiles(server)).toEqual([
      ["Garden (1).md", newer],
      ["Garden.md", SAME_LINE],
    ]);
    expect(server.files.get(GARDEN)?.version).toBe(3);
    expect(
      gardenWrites(server)
        .slice(2)
        .every(({ text }) => !text.includes("MINE")),
    ).toBe(true);
    expect(
      uploads.slice(0, 3).every((text) => text === MINE || text === BASE),
    ).toBe(true);
    expect(
      uploads.slice(3).every((text) => !text.includes("MINE") && text !== BASE),
    ).toBe(true);
  },
  120_000,
);

it("landed_lost_replay_refused_403_newer_typing_uses_the_landed_base", async () => {
  const server = garden();
  const held = gate();
  const put = script(server, ["lost", { hold: held, then: 403 }, "ok", "ok"]);
  const uploads = recordUploads(server);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(await until(() => put.attempts === 1)).toBe(true);
  await idle(40);
  write(app.area, BASE);
  saveNow(app.area);
  await held.entered;
  const newer = BASE.replace("Tail", "Tail NEW");
  write(app.area, newer);
  held.release();
  expect(await until(() => warnings(app).includes(reason(403)), 100, 100)).toBe(
    true,
  );
  expect(textOf(app.area)).toBe(newer);
  await settleAuto();
  expect(
    await until(
      () =>
        server.files.get(GARDEN)?.text === newer &&
        server.files.get(GARDEN)?.version === 3,
      100,
      100,
    ),
  ).toBe(true);
  await idle(60);
  await pass(120_000);
  await idle(30);
  const writes = gardenWrites(server);
  expect(
    writes.map(({ ifMatch, text, replay }) => ({ ifMatch, text, replay })),
  ).toEqual([
    { ifMatch: '"1"', text: MINE, replay: false },
    { ifMatch: '"2"', text: newer, replay: false },
  ]);
  expect(uploads.slice(0, 2)).toEqual([MINE, MINE]);
  expect(uploads.slice(2)).toEqual([newer]);
  expect(gardenFiles(server)).toEqual([["Garden.md", newer]]);
  expect(server.files.get(GARDEN)?.version).toBe(3);
  expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
  expect(put.attempts).toBe(3);
}, 120_000);

it("landed_lost_replay_refused_403_read_fails_once_and_newer_typing_survives", async () => {
  const server = garden();
  const held = gate();
  let reads = 0;
  const put = script(
    server,
    ["lost", { hold: held, then: 403 }, "ok", "ok"],
    (method, path) => {
      if (method === "GET" && path.endsWith("/content")) reads += 1;
      return undefined;
    },
  );
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(await until(() => put.attempts === 1)).toBe(true);
  await idle(40);
  write(app.area, BASE);
  saveNow(app.area);
  await held.entered;
  const newer = BASE.replace("Tail", "Tail NEW");
  write(app.area, newer);
  reads = 0;
  server.fail = (method) => {
    if (method === "GET") throw new TypeError("Failed to fetch");
  };
  held.release();
  expect(await until(() => warnings(app).includes(reason(403)), 100, 100)).toBe(
    true,
  );
  expect(textOf(app.area)).toBe(newer);
  expect(reads).toBe(1);
}, 120_000);

it("landed_lost_save_refused_on_replay_shows_the_file_and_never_joins_it_back", async () => {
  const server = garden();
  const app = await beginLost(server, ["lost", 403, "ok", "ok"]);
  write(app.area, BASE);
  await settleAuto();
  expect(await until(() => app.put.attempts === 2)).toBe(true);
  expect(await until(() => textOf(app.area) === MINE, 100, 100)).toBe(true);
  expectUndoWarning(app, 403);
  expectSaved(server, MINE, 2);
  const newer = MINE.replace("Tail", "Tail NEW");
  write(app.area, newer);
  saveNow(app.area);
  expect(
    await until(
      () => server.files.get(GARDEN)?.text === newer && ver(server) === 3,
      100,
      100,
    ),
  ).toBe(true);
  await idle(60);
  await pass(120_000);
  await idle(30);
  expectSaved(server, newer, 3);
  expect(gardenWrites(server).at(-1)).toMatchObject({
    ifMatch: '"2"',
    text: newer,
    replay: false,
  });
  expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
}, 120_000);

it.each(["stay", "leave"] as const)(
  "undo_after_replay_full_507_%s_waits_and_retries",
  async (mode) => {
    const server = garden();
    const app = await beginLost(server, ["lost", "ok", "full", "ok"]);
    write(app.area, BASE);
    if (mode === "stay") {
      await settleAuto();
      expect(await until(() => app.put.attempts === 3)).toBe(true);
      await idle(60);
      expect([
        gardenFiles(server),
        ver(server),
        textOf(app.area),
        !window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
      ]).toEqual([[["Garden.md", MINE]], 2, BASE, true]);
    } else {
      await switchTo(app.ui, "Backpack repair");
      expect(await until(() => app.put.attempts === 3)).toBe(true);
      await idle(60);
      expect(ver(server)).toBe(2);
    }
    expect(warnings(app)).toContain(reason(507));
    if (mode === "stay") await settleAuto();
    else {
      await switchTo(app.ui, "Garden");
      await settleAuto();
    }
    expect(
      await until(() => app.put.attempts === 4 && ver(server) === 3, 80, 100),
    ).toBe(true);
    await idle(60);
    await pass(120_000);
    await idle(30);
    expectEnd(server, app, BASE, 3, 4, [
      '"1" MINE write',
      '"1" MINE replay',
      '"2" BASE write',
    ]);
  },
  120_000,
);

it("undo_upload_fails_before_put_after_replay_keeps_unsettled_and_retries", async () => {
  const server = garden();
  let uploads = 0;
  const app = await beginLost(server, ["lost", "ok", "ok"], (method, path) => {
    if (method === "POST" && path === "/api/v1/uploads" && ++uploads === 3)
      return Promise.reject(new TypeError("Failed to fetch"));
    return undefined;
  });
  write(app.area, BASE);
  await settleAuto();
  expect(
    await until(() => uploads === 3 && app.put.attempts === 2, 80, 50),
  ).toBe(true);
  await idle(80);
  expect([
    gardenFiles(server),
    ver(server),
    textOf(app.area),
    app.put.attempts,
    !window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
  ]).toEqual([[["Garden.md", MINE]], 2, BASE, 2, true]);
  await settleAuto();
  expect(
    await until(() => app.put.attempts === 3 && ver(server) === 3, 80, 100),
  ).toBe(true);
  await idle(60);
  await pass(120_000);
  await idle(30);
  expectEnd(server, app, BASE, 3, 3, [
    '"1" MINE write',
    '"1" MINE replay',
    '"2" BASE write',
  ]);
});

it("lost_undo_does_not_flip_when_their_change_arrives_in_the_list", async () => {
  const server = garden();
  const app = await beginLost(server, ["lost", "ok", "ok", "ok"]);
  write(app.area, BASE);
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = MINE_OTHER_LINE;
    file.version = 3;
  }
  document.dispatchEvent(new Event("visibilitychange"));
  await idle(80);
  expect(textOf(app.area)).toBe(BASE);
  await settleAuto();
  expect(await until(() => textOf(app.area) === OTHER_LINE, 100, 100)).toBe(
    true,
  );
  await pass(120_000);
  await idle(30);
  expectEnd(server, app, OTHER_LINE, 4, 4, [
    '"1" MINE write',
    '"1" MINE replay',
    '"2" BASE write',
    '"3" OTHER write',
  ]);
});

it("lost_undo_then_tick_saves_tick_and_drops_removed_text", async () => {
  const server = garden();
  const app = await beginLost(server, ["lost", "ok", "ok"]);
  write(app.area, BASE);
  fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
  await settleAuto();
  expect(
    await until(() => server.files.get(GARDEN)?.text === TICKED, 100, 100),
  ).toBe(true);
  await pass(120_000);
  await idle(30);
  expectEnd(server, app, TICKED, 3, 3, [
    '"1" MINE write',
    '"1" MINE replay',
    '"2" TICKED write',
  ]);
});

it("lost_reopen_leave_before_ready_never_writes_empty", async () => {
  const server = garden();
  const held = gate();
  const app = await beginLost(server, ["lost", { hold: held, then: "ok" }]);
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Backpack repair" }));
  await idle(60);
  await held.entered;
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Garden" }));
  await pass(100);
  expect(app.ui.queryByRole("textbox", { name: "Text of Garden" })).toBeNull();
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Backpack repair" }));
  await pass(100);
  held.release();
  await idle(80);
  await pass(120_000);
  await idle(30);
  expect([
    gardenFiles(server),
    ver(server),
    app.put.attempts,
    gardenWrites(server).filter(({ text }) => text === ""),
  ]).toEqual([[["Garden.md", MINE]], 2, 2, []]);
});
