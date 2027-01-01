import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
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
import { textOf } from "./writing.ts";

const GARDEN = fileId(11);
const TEXT = "# Garden\n\nBeans\nPeas\n\nWater on Friday\n\nHarvest in July\n";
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

function shared(): NotesServer {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: TEXT,
    version: 1,
  });
  return server;
}

/** The note in one more window: another person, or the same one at another device. */
async function writer(server: NotesServer) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  const view = EditorView.findFromDOM(area);
  if (!view) throw new Error("no editor");
  return {
    ...app,
    area,
    view,
    /** Types `words` after `place`, as a person does. */
    type(words: string, place: string): void {
      const at = view.state.doc.toString().indexOf(place) + place.length;
      view.dispatch({
        changes: { from: at, insert: words },
        selection: { anchor: at + words.length },
        userEvent: "input.type",
      });
    },
    /** What stands before the cursor in its line. */
    before(): string {
      const { doc, selection } = view.state;
      const line = doc.lineAt(selection.main.head);
      return line.text.slice(0, selection.main.head - line.from);
    },
  };
}
const garden = (server: NotesServer): string =>
  server.files.get(GARDEN)?.text ?? "";
const copies = (server: NotesServer): string[] =>
  [...server.files.values()]
    .filter((one) => one.name.startsWith("Garden ("))
    .map((one) => one.text);

describe("Two people in one note", () => {
  it("changes_in_different_lines_are_joined", async () => {
    const server = shared();
    const anna = await writer(server);
    const ben = await writer(server);
    anna.type(" and corn", "Beans");
    await pass(PAUSE_MS / 2);
    ben.type(" or August", "July");
    await pass(PAUSE_MS * 2);
    const both = TEXT.replace("Beans", "Beans and corn").replace(
      "July",
      "July or August",
    );
    await vi.waitFor(() => {
      expect(garden(server)).toBe(both);
    });
    expect(copies(server)).toEqual([]);
    await vi.waitFor(() => {
      expect(textOf(ben.area)).toBe(both);
    });
    expect(ben.calls.toast.map(({ message }) => message)).toEqual([
      "Changes somebody else made in Garden were added.",
    ]);
    // The cursor is where Ben left it, and undo takes back only what Ben typed.
    expect(ben.before()).toBe("Harvest in July or August");
    undo(ben.view);
    expect(textOf(ben.area)).toBe(TEXT.replace("Beans", "Beans and corn"));
    // Anna gets the other change without asking.
    await pass(LONGEST_MS + 1000);
    await vi.waitFor(() => {
      expect(textOf(anna.area)).toBe(garden(server));
    });
    expect(anna.before()).toBe("Beans and corn");
  });

  it("everything_both_typed_in_a_while_is_there", async () => {
    const server = shared();
    const anna = await writer(server);
    const ben = await writer(server);
    const typed: string[] = [];
    for (let round = 0; round < 12; round++) {
      const [a, b] = [` a${String(round)}.`, ` b${String(round)}.`];
      anna.type(a, "Beans");
      await pass(PAUSE_MS * 0.7);
      ben.type(b, "July");
      typed.push(a, b);
      await pass(PAUSE_MS * (round % 3 ? 0.7 : 1.4));
    }
    await pass(LONGEST_MS * 2);
    await vi.waitFor(() => {
      for (const words of typed) expect(garden(server)).toContain(words);
      expect(textOf(anna.area)).toBe(garden(server));
      expect(textOf(ben.area)).toBe(garden(server));
    });
    for (const words of typed)
      expect(garden(server).split(words)).toHaveLength(2);
    expect(copies(server)).toEqual([]);
    // They need not hear of it again and again.
    for (const { calls } of [anna, ben])
      expect(calls.toast.length).toBeLessThanOrEqual(1);
  });

  for (const then of ["ticks a box", "takes it back"])
    it(`who_types_during_the_join_and_${then}`, async () => {
      const server = shared();
      const text = `${TEXT}\n- [ ] Rain barrel\n`;
      const { api } = server;
      let puts = 0;
      let goOn = (): void => undefined;
      server.api = {
        ...api,
        fetch: async (path, init) => {
          // The second one saves the joined text.
          if (init?.method === "PUT" && ++puts === 2)
            await new Promise<void>((done) => {
              goOn = done;
            });
          return api.fetch(path, init);
        },
      };
      const file = server.files.get(GARDEN);
      if (!file) throw new Error("no note");
      file.text = text;
      const ben = await writer(server);
      Object.assign(file, {
        text: text.replace("Beans", "Beans and corn"),
        version: 2,
      });
      ben.type(" or August", "July");
      await pass(PAUSE_MS + 200);
      await vi.waitFor(() => {
        expect(puts).toBe(2);
      });
      ben.type(" or later", "August");
      goOn();
      const both = text
        .replace("Beans", "Beans and corn")
        .replace("July", "July or August");
      await vi.waitFor(() => {
        expect(textOf(ben.area)).toBe(
          both.replace("August", "August or later"),
        );
      });
      if (then === "ticks a box") {
        ben.ui.getByRole("checkbox", { name: /Rain barrel/ }).click();
        await pass(LONGEST_MS);
        await vi.waitFor(() => {
          expect(garden(server)).toBe(
            both.replace("August", "August or later").replace("[ ]", "[x]"),
          );
        });
      } else {
        undo(ben.view);
        expect(textOf(ben.area)).toBe(both);
        await pass(LONGEST_MS);
        expect(garden(server)).toBe(both);
        // The file has this text already, so no save is made for it.
        expect(puts).toBe(2);
      }
      expect(copies(server)).toEqual([]);
    });

  it("changes_in_the_same_line_make_exactly_one_copy", async () => {
    const server = shared();
    const anna = await writer(server);
    const ben = await writer(server);
    anna.type(" and corn", "Beans");
    await pass(PAUSE_MS / 2);
    ben.type(" and leek", "Beans");
    await pass(PAUSE_MS * 2);
    await vi.waitFor(() => {
      expect(copies(server)).toEqual([TEXT.replace("Beans", "Beans and leek")]);
    });
    expect(garden(server)).toBe(TEXT.replace("Beans", "Beans and corn"));
    for (let round = 0; round < 4; round++) {
      ben.type("!", "leek");
      anna.type("!", "corn");
      await pass(PAUSE_MS * 2);
    }
    await vi.waitFor(() => {
      expect(copies(server)).toEqual([
        TEXT.replace("Beans", "Beans and leek!!!!"),
      ]);
    });
    expect(garden(server)).toBe(TEXT.replace("Beans", "Beans and corn!!!!"));
  });

  it("a_note_that_moves_on_is_joined_again_and_then_kept_apart", async () => {
    const server = shared();
    let reads = 0;
    let moves = 0;
    // Somebody else saves each time after Ben's window has read the newest text.
    const { api } = server;
    server.api = {
      ...api,
      fetch: async (path, init) => {
        const answer = await api.fetch(path, init);
        if (
          path.includes("/content") &&
          init?.method !== "PUT" &&
          reads++ < moves
        ) {
          const now = server.files.get(GARDEN);
          if (now) {
            now.text = `${String(reads)}\n${now.text}`;
            now.version += 1;
          }
        }
        return answer;
      },
    };
    const ben = await writer(server);
    reads = 0;
    moves = 2;
    const now = server.files.get(GARDEN);
    if (now) Object.assign(now, { text: `0\n${TEXT}`, version: 2 });
    ben.type(" or August", "July");
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(garden(server)).toBe(
        `2\n1\n0\n${TEXT.replace("July", "July or August")}`,
      );
    });
    expect(copies(server)).toEqual([]);
    reads = 0;
    moves = 100;
    if (now) Object.assign(now, { text: `x\n${now.text}`, version: 9 });
    ben.type("!", "August");
    await pass(PAUSE_MS + 200);
    await vi.waitFor(() => {
      expect(copies(server)).toHaveLength(1);
    });
    expect(copies(server)[0]).toContain("July or August!");
  });

  it("a_person_who_lost_access_keeps_their_text", async () => {
    const server = shared();
    const ben = await writer(server);
    server.fail = (method, path) =>
      method === "PUT" || path.includes("/content")
        ? problem(404, "urn:stube:problem:not-found")
        : undefined;
    ben.type(" or August", "July");
    await pass(PAUSE_MS + 200);
    expect((await ben.ui.findByRole("alert")).textContent).toContain(
      "You can no longer open this note.",
    );
    expect(textOf(ben.area)).toContain("July or August");
    expect(garden(server)).toBe(TEXT);
  });
});
