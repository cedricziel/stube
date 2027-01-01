import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it } from "vitest";
import "../src/notes/join.ts";
import { parseInPage } from "./parse-in-page.ts";
import {
  BASE,
  GARDEN,
  MINE,
  SAME_LINE,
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
  script,
  settleAuto,
  switchTo,
  until,
  warnings,
} from "./notes-unsettled.ts";
import { saveNow, textOf, write } from "./writing.ts";

beforeAll(parseInPage);
beforeEach(fakeTimers);
afterEach(cleanupAll);

it("undo_in_flight_leave_writes_undo_once", async () => {
  const server = garden();
  const held = gate();
  const put = script(server, [{ hold: held, then: "ok" }, "ok"]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  await held.entered;
  write(app.area, BASE);
  await switchTo(app.ui, "Backpack repair");
  held.release();
  expect(
    await until(
      () => put.attempts === 2 && server.files.get(GARDEN)?.version === 3,
    ),
  ).toBe(true);
  await pass(120_000);
  await idle(30);
  const back = await switchTo(app.ui, "Garden");
  const writes = gardenWrites(server);
  expect({
    files: gardenFiles(server),
    version: server.files.get(GARDEN)?.version,
    page: textOf(back),
    writes: writes.map(({ ifMatch, text, replay }) => ({
      ifMatch,
      text,
      replay,
    })),
    keys: new Set(writes.map(({ key }) => key)).size,
    keysPresent: writes.every(({ key }) => key !== null),
  }).toEqual({
    files: [["Garden.md", BASE]],
    version: 3,
    page: BASE,
    writes: [
      { ifMatch: '"1"', text: MINE, replay: false },
      { ifMatch: '"2"', text: BASE, replay: false },
    ],
    keys: 2,
    keysPresent: true,
  });
});

it("undo_after_first_save_finishes_writes_undo", async () => {
  const server = garden();
  const put = script(server, ["ok", "ok"]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(
    await until(
      () => put.attempts === 1 && server.files.get(GARDEN)?.version === 2,
    ),
  ).toBe(true);
  write(app.area, BASE);
  saveNow(app.area);
  expect(
    await until(
      () => put.attempts === 2 && server.files.get(GARDEN)?.version === 3,
    ),
  ).toBe(true);
  await pass(120_000);
  await idle(30);
  const writes = gardenWrites(server);
  expect({
    files: gardenFiles(server),
    version: server.files.get(GARDEN)?.version,
    page: textOf(app.area),
    writes: writes.map(({ ifMatch, text, replay }) => ({
      ifMatch,
      text,
      replay,
    })),
  }).toEqual({
    files: [["Garden.md", BASE]],
    version: 3,
    page: BASE,
    writes: [
      { ifMatch: '"1"', text: MINE, replay: false },
      { ifMatch: '"2"', text: BASE, replay: false },
    ],
  });
});

it.each([403, 404] as const)(
  "undo_after_staying_when_first_save_succeeds_and_undo_refused_%i",
  async (status) => {
    const server = garden();
    const held = gate();
    let gets = 0;
    let uploads = 0;
    const put = script(
      server,
      [{ hold: held, then: "ok" }, status],
      (method, path) => {
        if (method === "GET" && path.endsWith("/content")) gets += 1;
        if (method === "POST" && path === "/api/v1/uploads") uploads += 1;
        return undefined;
      },
    );
    const app = await open(server);
    server.fail = (method) => {
      if (method === "GET") throw new TypeError("Failed to fetch");
    };
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    const reads = gets;
    write(app.area, BASE);
    saveNow(app.area);
    held.release();
    await idle(80);
    expect(
      await until(
        () => put.attempts === 2 && textOf(app.area) === MINE,
        80,
        100,
      ),
    ).toBe(true);
    expect(gets).toBe(reads);
    expectUndoWarning(app, status);
    expect(app.ui.queryByRole("button", { name: "Save note" })).toBeNull();
    expect(
      app.ui.queryByRole("button", { name: "Discard my changes" }),
    ).toBeNull();
    const before = put.attempts;
    const beforeUploads = uploads;
    server.fail = undefined;
    await pass(120_000);
    await idle(30);
    expect({
      attempts: put.attempts,
      uploads,
      reads: gets,
      files: gardenFiles(server),
      version: server.files.get(GARDEN)?.version,
      page: textOf(app.area),
    }).toEqual({
      attempts: 2,
      uploads: beforeUploads,
      reads,
      files: [["Garden.md", MINE]],
      version: 2,
      page: MINE,
    });
    expect(before).toBe(2);
  },
  120_000,
);

it("queued_undo_same_line_conflict_warns_once_and_shows_theirs", async () => {
  const server = garden();
  const first = gate();
  const second = gate();
  const put = script(server, [
    { hold: first, then: "ok" },
    { hold: second, then: "ok" },
    "ok",
  ]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  await first.entered;
  write(app.area, BASE);
  saveNow(app.area);
  first.release();
  expect(await until(() => put.attempts === 2)).toBe(true);
  await second.entered;
  const file = server.files.get(GARDEN);
  if (!file) throw new Error("no Garden");
  file.text = SAME_LINE;
  file.version = 3;
  second.release();
  expect(await until(() => textOf(app.area) === SAME_LINE, 100, 100)).toBe(
    true,
  );
  await idle(80);
  const why = "Someone else changed this note, so their text stays.";
  const said = warnings(app);
  expect(said.split(why).length - 1).toBe(1);
  expect(said).not.toContain("add files");
  await pass(120_000);
  await idle(30);
  expect({
    attempts: put.attempts,
    files: gardenFiles(server),
    version: server.files.get(GARDEN)?.version,
    page: textOf(app.area),
  }).toEqual({
    attempts: 2,
    files: [["Garden.md", SAME_LINE]],
    version: 3,
    page: SAME_LINE,
  });
}, 120_000);

it.each(["same", "different"] as const)(
  "refused_undo_then_remote_%s_edit_keeps_both_writers",
  async (where) => {
    const server = garden();
    const held = gate();
    const put = script(server, [{ hold: held, then: "ok" }, 403, "ok", "ok"]);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    write(app.area, BASE);
    saveNow(app.area);
    held.release();
    expect(
      await until(
        () => put.attempts === 2 && textOf(app.area) === MINE,
        80,
        100,
      ),
    ).toBe(true);
    const theirs =
      where === "same"
        ? MINE.replace("Two MINE", "Two MINE THEIRS")
        : MINE.replace("One", "One THEIRS");
    const mine =
      where === "same"
        ? MINE.replace("Two MINE", "Two MINE MINE")
        : MINE.replace("Tail", "Tail NEW");
    const file = server.files.get(GARDEN);
    if (file) {
      file.text = theirs;
      file.version = 3;
    }
    write(app.area, mine);
    saveNow(app.area);
    if (where === "same") {
      expect(
        await until(
          () =>
            server.files.get(GARDEN)?.text === theirs &&
            gardenFiles(server).length === 2 &&
            put.attempts === 3,
          100,
          100,
        ),
      ).toBe(true);
      expect(gardenFiles(server)).toEqual([
        ["Garden (1).md", mine],
        ["Garden.md", theirs],
      ]);
    } else {
      const both = mine.replace("One", "One THEIRS");
      expect(
        await until(
          () => server.files.get(GARDEN)?.text === both && put.attempts === 4,
          100,
          100,
        ),
      ).toBe(true);
      expect(gardenFiles(server)).toEqual([["Garden.md", both]]);
    }
    await pass(120_000);
    await idle(30);
    expect(put.attempts).toBe(where === "same" ? 3 : 4);
  },
  120_000,
);

it.each([403, 404] as const)(
  "queued_newer_save_survives_refused_undo_%i",
  async (status) => {
    const server = garden();
    const held = gate();
    const put = script(server, [{ hold: held, then: "ok" }, status, "ok"]);
    const app = await open(server);
    const newer = BASE.replace("Tail", "Tail MORE");
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    write(app.area, BASE);
    saveNow(app.area);
    write(app.area, newer);
    saveNow(app.area);
    held.release();
    expect(
      await until(
        () => put.attempts === 3 && server.files.get(GARDEN)?.text === newer,
        100,
        100,
      ),
    ).toBe(true);
    await idle(60);
    expect({
      text: textOf(app.area),
      said: app.el.querySelector(".said")?.textContent,
      alert: app.ui.queryByRole("alert"),
    }).toEqual({
      text: newer,
      said: "Saved",
      alert: null,
    });
    await pass(120_000);
    await idle(30);
    expect({
      files: gardenFiles(server),
      version: server.files.get(GARDEN)?.version,
      text: textOf(app.area),
    }).toEqual({
      files: [["Garden.md", newer]],
      version: 3,
      text: newer,
    });
  },
  120_000,
);

it.each([403, 404] as const)(
  "typing_during_refused_undo_survives_%i",
  async (status) => {
    const server = garden();
    const held = gate();
    const refusal = gate();
    const newer = BASE.replace("Tail", "Tail NEW");
    const put = script(server, [
      { hold: held, then: "ok" },
      { hold: refusal, then: status },
      "ok",
    ]);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    write(app.area, BASE);
    saveNow(app.area);
    held.release();
    await refusal.entered;
    write(app.area, newer);
    refusal.release();
    await idle(80);
    expect(textOf(app.area)).toBe(newer);
    saveNow(app.area);
    expect(
      await until(
        () => put.attempts === 3 && server.files.get(GARDEN)?.text === newer,
        100,
        100,
      ),
    ).toBe(true);
    await pass(120_000);
    await idle(30);
    expect({
      files: gardenFiles(server),
      version: server.files.get(GARDEN)?.version,
      text: textOf(app.area),
    }).toEqual({
      files: [["Garden.md", newer]],
      version: 3,
      text: newer,
    });
  },
  120_000,
);

it.each(["autosave", "save"] as const)(
  "undo_during_first_save_refused_later_%s",
  async (trigger) => {
    const server = garden();
    const held = gate();
    const put = script(server, [{ hold: held, then: "ok" }, 403]);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    write(app.area, BASE);
    held.release();
    expect(
      await until(
        () => put.attempts === 1 && server.files.get(GARDEN)?.version === 2,
      ),
    ).toBe(true);
    await idle(80);
    if (trigger === "save") saveNow(app.area);
    else await settleAuto();
    expect(
      await until(
        () => put.attempts === 2 && textOf(app.area) === MINE,
        80,
        100,
      ),
    ).toBe(true);
    expectUndoWarning(app, 403);
    expect(app.ui.queryByRole("button", { name: "Save note" })).toBeNull();
    expect(
      app.ui.queryByRole("button", { name: "Discard my changes" }),
    ).toBeNull();
    const before = put.attempts;
    await pass(120_000);
    await idle(30);
    expect({
      attempts: put.attempts,
      files: gardenFiles(server),
      version: server.files.get(GARDEN)?.version,
      page: textOf(app.area),
    }).toEqual({
      attempts: 2,
      files: [["Garden.md", MINE]],
      version: 2,
      page: MINE,
    });
    expect(before).toBe(2);
  },
  120_000,
);

it("undo_after_first_save_finishes_refused_keeps_normal_save", async () => {
  const server = garden();
  const put = script(server, ["ok", 403]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  expect(
    await until(
      () => put.attempts === 1 && server.files.get(GARDEN)?.version === 2,
    ),
  ).toBe(true);
  write(app.area, BASE);
  saveNow(app.area);
  expect(await until(() => put.attempts === 2)).toBe(true);
  await idle(60);
  expect(app.ui.queryByRole("alert")?.textContent).toContain(
    "Nothing was saved",
  );
  expect(app.ui.queryByRole("button", { name: "Save note" })).not.toBeNull();
  expect(
    app.ui.queryByRole("button", { name: "Discard my changes" }),
  ).not.toBeNull();
  expect(textOf(app.area)).toBe(BASE);
  await pass(120_000);
  await idle(30);
  expect(put.attempts).toBe(2);
  expect(gardenFiles(server)).toEqual([["Garden.md", MINE]]);
  expect(server.files.get(GARDEN)?.version).toBe(2);
});

it.each(["stay", "leave"] as const)(
  "undo_in_flight_after_refused_first_save_%s_writes_nothing",
  async (mode) => {
    const server = garden();
    const held = gate();
    const put = script(server, [{ hold: held, then: 403 }]);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    write(app.area, BASE);
    if (mode === "stay") saveNow(app.area);
    else await switchTo(app.ui, "Backpack repair");
    held.release();
    await idle(80);
    expect(put.attempts).toBe(1);
    expect(gardenFiles(server)).toEqual([["Garden.md", BASE]]);
    expect(server.files.get(GARDEN)?.version).toBe(1);
    if (mode === "stay") {
      expect(app.el.querySelector(".said")?.textContent).not.toBe("Saved");
    } else {
      expect(textOf(await switchTo(app.ui, "Garden"))).toBe(BASE);
    }
  },
);

it.each([403, 404] as const)(
  "undo_after_leaving_when_first_save_succeeds_and_undo_refused_%i",
  async (status) => {
    const server = garden();
    const held = gate();
    const put = script(server, [{ hold: held, then: "ok" }, status]);
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    await held.entered;
    write(app.area, BASE);
    await switchTo(app.ui, "Backpack repair");
    held.release();
    await idle(80);
    expectUndoWarning(app, status);
    const before = put.attempts;
    await pass(120_000);
    await idle(30);
    expect(put.attempts).toBe(2);
    const back = await switchTo(app.ui, "Garden");
    expect({
      attempts: put.attempts,
      files: gardenFiles(server),
      version: server.files.get(GARDEN)?.version,
      page: textOf(back),
    }).toEqual({
      attempts: 2,
      files: [["Garden.md", MINE]],
      version: 2,
      page: MINE,
    });
    expect(before).toBe(2);
  },
  120_000,
);

it("reopen_leave_before_ready_never_writes_empty", async () => {
  const server = garden();
  const held = gate();
  const put = script(server, [{ hold: held, then: "ok" }, "ok"]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  await held.entered;
  await switchTo(app.ui, "Backpack repair");
  await idle(40);
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Garden" }));
  await pass(100);
  expect(app.ui.queryByRole("textbox", { name: "Text of Garden" })).toBeNull();
  fireEvent.click(app.ui.getByRole("treeitem", { name: "Backpack repair" }));
  await pass(100);
  held.release();
  await idle(80);
  await pass(120_000);
  await idle(30);
  expect({
    files: gardenFiles(server),
    attempts: put.attempts,
    emptyWrites: gardenWrites(server).filter(({ text }) => text === ""),
  }).toEqual({
    files: [["Garden.md", MINE]],
    attempts: 2,
    emptyWrites: [],
  });
});

it.each(
  ([true, false] as const).flatMap((landed) =>
    (["stay", "leave"] as const).map((mode) => [landed, mode] as const),
  ),
)(
  "lost_undo_with_same_line_change_makes_no_copy_landed=%s_%s",
  async (landed, mode) => {
    const server = garden();
    const put = script(
      server,
      landed ? ["lost", "ok", "ok"] : ["drop", "ok", "ok"],
    );
    const app = await open(server);
    write(app.area, MINE);
    saveNow(app.area);
    expect(await until(() => put.attempts >= 1, 80, 50)).toBe(true);
    await idle(40);
    const file = server.files.get(GARDEN);
    if (file) {
      file.text = SAME_LINE;
      file.version = landed ? 3 : 2;
    }
    write(app.area, BASE);
    if (mode === "stay") {
      await settleAuto();
      document.dispatchEvent(new Event("visibilitychange"));
      await idle(80);
    } else {
      await switchTo(app.ui, "Backpack repair");
      await settleAuto();
      await idle(80);
    }
    await pass(120_000);
    await idle(30);
    expect({
      files: gardenFiles(server),
      version: server.files.get(GARDEN)?.version,
      copies: [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden ("))
        .map(({ name, text }) => [name, text]),
      posts: server.writes.filter(({ method }) => method === "POST").length,
    }).toEqual({
      files: [["Garden.md", SAME_LINE]],
      version: landed ? 3 : 2,
      copies: [],
      posts: 0,
    });
  },
  120_000,
);

it("control_no_undo_in_flight_leave_writes_today", async () => {
  const server = garden();
  const held = gate();
  script(server, [{ hold: held, then: "ok" }, "ok"]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  await held.entered;
  await switchTo(app.ui, "Backpack repair");
  held.release();
  await idle(80);
  await pass(120_000);
  await idle(30);
  expect({
    files: gardenFiles(server),
    version: server.files.get(GARDEN)?.version,
    writes: gardenWrites(server).map(({ ifMatch, text, replay }) => ({
      ifMatch,
      text,
      replay,
    })),
  }).toEqual({
    files: [["Garden.md", MINE]],
    version: 2,
    writes: [
      { ifMatch: '"1"', text: MINE, replay: false },
      { ifMatch: '"2"', text: MINE, replay: false },
    ],
  });
});

it("control_undo_then_retype_in_flight_leave_writes_today", async () => {
  const server = garden();
  const held = gate();
  script(server, [{ hold: held, then: "ok" }, "ok"]);
  const app = await open(server);
  write(app.area, MINE);
  saveNow(app.area);
  await held.entered;
  write(app.area, BASE);
  write(app.area, MINE);
  await switchTo(app.ui, "Backpack repair");
  held.release();
  await idle(80);
  await pass(120_000);
  await idle(30);
  expect({
    files: gardenFiles(server),
    version: server.files.get(GARDEN)?.version,
    writes: gardenWrites(server).map(({ ifMatch, text, replay }) => ({
      ifMatch,
      text,
      replay,
    })),
  }).toEqual({
    files: [["Garden.md", MINE]],
    version: 2,
    writes: [
      { ifMatch: '"1"', text: MINE, replay: false },
      { ifMatch: '"2"', text: MINE, replay: false },
    ],
  });
});
