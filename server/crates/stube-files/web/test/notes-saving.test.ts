import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LONGEST_MS, PAUSE_MS } from "../src/notes/pace.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  BOOK,
  type NotesServer,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { saveNow, textOf, write } from "./writing.ts";

const GARDEN = fileId(11);
const cleanup: (() => unknown)[] = [];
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

async function edit(server: NotesServer = filled()) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  return {
    ...app,
    server,
    area,
    garden: () => server.files.get(GARDEN),
    said: () => app.el.querySelector(".said"),
  };
}

async function begin(server: NotesServer = filled()) {
  const app = openNotes(server, "/");
  cleanup.push(() => app.unmount());
  await app.ui.findByRole("tree");
  fireEvent.click(app.ui.getByRole("button", { name: "New note" }));
  const area = await app.ui.findByRole("textbox", {
    name: "Text of the new note",
  });
  const own = () =>
    [...server.files].filter(([id]) => id !== GARDEN).map(([, one]) => one);
  return { ...app, server, area, before: own().length, own };
}

/** Holds every save until `goOn`. */
function slow(server: NotesServer) {
  const { api } = server;
  const sent: string[] = [];
  let goOn = (): void => undefined;
  server.api = {
    ...api,
    fetch: async (path, init) => {
      if (init?.method === "PUT") {
        sent.push(path);
        await new Promise<void>((done) => {
          goOn = done;
        });
      }
      return api.fetch(path, init);
    },
  };
  return {
    sent,
    goOn: () => {
      goOn();
    },
  };
}

describe("Saving while writing", () => {
  it("a_pause_saves", async () => {
    const { area, garden, said } = await edit();
    write(area, "Beans in June");
    expect(said()?.textContent.trim()).toBe("Saving…");
    await pass(PAUSE_MS - 200);
    expect(garden()?.version).toBe(1);
    await pass(400);
    await vi.waitFor(() => {
      expect(garden()).toMatchObject({ text: "Beans in June", version: 2 });
      expect(said()?.textContent.trim()).toBe("Saved");
    });
    // It is not read out each time.
    expect(said()?.getAttribute("aria-live")).toBe("off");
    await pass(LONGEST_MS * 2);
    expect(garden()?.version).toBe(2);
  });

  it("writing_without_a_pause_is_saved_too", async () => {
    const { area, garden } = await edit();
    for (let words = 0; words < 31; words++) {
      write(area, `Beans ${String(words)}`);
      await pass(1000);
    }
    expect(garden()?.version).toBe(2);
  });

  it("text_that_is_back_as_it_was_makes_no_version", async () => {
    const { area, garden } = await edit();
    write(area, "Beans in June");
    write(area, "Beans in May");
    await pass(PAUSE_MS * 2);
    expect(garden()?.version).toBe(1);
  });

  it("one_save_at_a_time", async () => {
    const server = filled();
    const { sent, goOn } = slow(server);
    const { area, garden } = await edit(server);
    write(area, "One");
    await pass(PAUSE_MS + 200);
    expect(sent).toHaveLength(1);
    write(area, "One two");
    await pass(PAUSE_MS * 3);
    expect(sent).toHaveLength(1);
    goOn();
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(sent).toHaveLength(2);
    });
    goOn();
    await vi.waitFor(() => {
      expect(garden()).toMatchObject({ text: "One two", version: 3 });
    });
    expect(
      [...server.files.values()].filter((one) => one.name.includes("(")),
    ).toEqual([]);
  });

  it("without_a_connection_the_text_stays_and_goes_later", async () => {
    const { area, server, garden, said, ui } = await edit();
    server.fail = (method) =>
      method === "PUT"
        ? problem(503, "urn:stube:problem:unavailable")
        : undefined;
    write(area, "Beans in June");
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(said()?.textContent.trim()).toBe("Not saved: no connection");
    });
    expect(said()?.getAttribute("aria-live")).toBe("polite");
    expect(ui.queryByRole("alert")).toBeNull();
    write(area, "Beans in June and July");
    server.fail = undefined;
    await pass(LONGEST_MS);
    await vi.waitFor(() => {
      expect(garden()).toMatchObject({
        text: "Beans in June and July",
        version: 2,
      });
      expect(said()?.textContent.trim()).toBe("Saved");
    });
    expect(said()?.getAttribute("aria-live")).toBe("polite");
    expect(textOf(area)).toBe("Beans in June and July");
  });

  it("a_server_that_stays_down_is_asked_less_and_less", async () => {
    const { area, server, garden } = await edit();
    const asked: number[] = [];
    server.fail = (method) => {
      if (method !== "PUT") return undefined;
      asked.push(Date.now());
      return problem(503, "urn:stube:problem:unavailable");
    };
    const pauses = () =>
      asked.slice(1).map((at, n) => Math.round((at - (asked[n] ?? 0)) / 1000));
    write(area, "Beans in June");
    for (let n = 0; n < 260; n++) await pass(500);
    expect(pauses().slice(0, 5)).toEqual([5, 10, 20, 30, 30]);
    server.fail = undefined;
    await pass(LONGEST_MS + 1000);
    await vi.waitFor(() => {
      expect(garden()?.text).toBe("Beans in June");
    });
    // After an answer it begins with short pauses again.
    asked.length = 0;
    server.fail = (method) => {
      if (method !== "PUT") return undefined;
      asked.push(Date.now());
      return problem(503, "urn:stube:problem:unavailable");
    };
    write(area, "Beans in July");
    for (let n = 0; n < 50; n++) await pass(500);
    expect(pauses().slice(0, 2)).toEqual([5, 10]);
  });

  it("a_refusal_is_said_once_and_not_repeated", async () => {
    const { area, server, garden, ui, said } = await edit();
    let asked = 0;
    server.fail = (method) => {
      if (method !== "PUT") return undefined;
      asked += 1;
      return problem(403, "urn:stube:problem:forbidden");
    };
    write(area, "Beans in June");
    await pass(PAUSE_MS + 200);
    expect((await ui.findByRole("alert")).textContent).toContain(
      "You can view this note but not change it.",
    );
    expect(said()?.textContent.trim()).toBe("Not saved");
    write(area, "Beans in June and July");
    await pass(LONGEST_MS * 2);
    expect(asked).toBe(1);
    expect(textOf(area)).toBe("Beans in June and July");
    expect(garden()?.version).toBe(1);
    server.fail = undefined;
    fireEvent.click(ui.getByRole("button", { name: "Save note" }));
    await vi.waitFor(() => {
      expect(garden()?.text).toBe("Beans in June and July");
    });
  });

  it("without_space_writing_on_tries_again", async () => {
    const server = filled();
    const { sent, goOn } = slow(server);
    const { area, garden, ui, said } = await edit(server);
    server.fail = (method) =>
      method === "PUT"
        ? problem(507, "urn:stube:problem:insufficient-storage", "Full")
        : undefined;
    write(area, "Beans in June");
    await pass(PAUSE_MS + 200);
    goOn();
    const alert = await ui.findByRole("alert");
    expect(alert.textContent).toContain("There isn't enough storage space.");

    await pass(1000);
    write(area, "Beans in June and July");
    await pass(PAUSE_MS + 200);
    expect(sent).toHaveLength(2);
    // What was said stands until the server answers, so it neither blinks nor is read out again.
    expect(ui.getByRole("alert")).toBe(alert);
    goOn();
    await pass(200);
    expect(ui.getByRole("alert")).toBe(alert);
    expect(said()?.textContent.trim()).toBe("Not saved");

    server.fail = undefined;
    write(area, "Beans in June, July and August");
    await pass(PAUSE_MS + 200);
    goOn();
    await vi.waitFor(() => {
      expect(garden()).toMatchObject({
        text: "Beans in June, July and August",
        version: 2,
      });
      expect(said()?.textContent.trim()).toBe("Saved");
    });
    expect(said()?.getAttribute("aria-live")).toBe("polite");
    expect(ui.queryByRole("alert")).toBeNull();
    expect(textOf(area)).toBe("Beans in June, July and August");
  });

  it("space_that_is_free_later_is_found_without_writing", async () => {
    const { area, server, garden, ui } = await edit();
    const asked: number[] = [];
    server.fail = (method) => {
      if (method !== "PUT") return undefined;
      asked.push(Date.now());
      return problem(507, "urn:stube:problem:insufficient-storage", "Full");
    };
    write(area, "Beans in June");
    for (let n = 0; n < 260; n++) await pass(500);
    expect(
      asked
        .slice(1, 6)
        .map((at, n) => Math.round((at - (asked[n] ?? 0)) / 1000)),
    ).toEqual([5, 10, 20, 30, 30]);
    const tries = asked.length;
    // The person need not wait for that.
    fireEvent.click(ui.getByRole("button", { name: "Save note" }));
    await vi.waitFor(() => {
      expect(asked).toHaveLength(tries + 1);
    });
    await ui.findByRole("alert");

    server.fail = undefined;
    await pass(LONGEST_MS + 1000);
    await vi.waitFor(() => {
      expect(garden()).toMatchObject({ text: "Beans in June", version: 2 });
    });
    expect(ui.queryByRole("alert")).toBeNull();
  });

  it("without_space_for_a_separate_file_there_is_one_in_the_end", async () => {
    const { area, server, garden, ui } = await edit();
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Theirs",
      version: 2,
    });
    const others = () =>
      [...server.files].filter(([id]) => id !== GARDEN).map(([, one]) => one);
    const before = others().length;
    let refused = 0;
    server.fail = (method, path) => {
      if (method !== "POST" || !path.endsWith("/files")) return undefined;
      refused += 1;
      return problem(507, "urn:stube:problem:insufficient-storage", "Full");
    };
    // The first save imports the joining code; wait for it before the fake retry clock moves on.
    await import("../src/notes/join.ts");
    write(area, "Mine");
    for (let n = 0; n < 80; n++) await pass(500);
    expect(refused).toBeGreaterThan(2);
    expect(others()).toHaveLength(before);
    expect(garden()?.text).toBe("Theirs");
    expect(textOf(area)).toBe("Mine");

    server.fail = undefined;
    await pass(LONGEST_MS + 1000);
    expect(
      await ui.findByText("Garden (1)", { selector: ".file" }),
    ).toBeTruthy();
    await pass(LONGEST_MS * 2);
    expect(others()).toHaveLength(before + 1);
    expect(others().at(-1)).toMatchObject({
      name: "Garden (1).md",
      text: "Mine",
    });
    expect(garden()?.text).toBe("Theirs");
  });

  it("both_texts_are_kept_when_somebody_else_wrote", async () => {
    const { area, server, garden, ui } = await edit();
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Theirs",
      version: 2,
    });
    write(area, "Mine");
    await pass(PAUSE_MS + 200);
    expect(
      await ui.findByText("Garden (1)", { selector: ".file" }),
    ).toBeTruthy();
    expect(garden()?.text).toBe("Theirs");
    // Writing goes on in the separate note, which stays the only one.
    write(area, "Mine, and more");
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(
        [...server.files.values()]
          .filter((one) => one.name.startsWith("Garden ("))
          .map((one) => one.text),
      ).toEqual(["Mine, and more"]);
    });
  });

  it("a_new_note_waits_for_its_first_line", async () => {
    const { area, own, before, ui } = await begin();
    write(area, "Shop");
    await pass(LONGEST_MS * 2);
    expect(own()).toHaveLength(before);
    expect(ui.getByText("Not saved yet")).toBeTruthy();
    write(area, "Shopping\n");
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(own().map((one) => one.name)).toContain("Shopping.md");
    });
    // The name stays when the first line changes.
    write(area, "Shopping on Friday\nMilk");
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(own()).toContainEqual(
        expect.objectContaining({
          name: "Shopping.md",
          text: "Shopping on Friday\nMilk",
        }),
      );
    });
    expect(own()).toHaveLength(before + 1);
  });

  it("a_save_by_hand_is_read_out", async () => {
    const { area, said } = await edit();
    write(area, "Beans in June");
    saveNow(area);
    await vi.waitFor(() => {
      expect(said()?.textContent.trim()).toBe("Saved");
    });
    expect(said()?.getAttribute("aria-live")).toBe("polite");
  });
});
