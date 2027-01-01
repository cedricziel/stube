import { fireEvent } from "@testing-library/dom";
import { expect, vi } from "vitest";
import { pathId } from "../src/api.ts";
import { PAUSE_MS } from "../src/notes/pace.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  BOOK,
  filled,
  type NotesServer,
  notePath,
  openNotes,
} from "./notes-server.ts";

export const GARDEN = fileId(11);
export const BASE = "- [ ] Milk\n\nOne\n\nTwo\n\nTail";
export const MINE = BASE.replace("Two", "Two MINE");
export const SAME_LINE = BASE.replace("Two", "Two THEIRS");
export const OTHER_LINE = BASE.replace("One", "One THEIRS");
export const MINE_OTHER_LINE = MINE.replace("One", "One THEIRS");
export const TICKED = BASE.replace("[ ]", "[x]");

export const cleanup: (() => unknown)[] = [];
export const fakeTimers = (): void => {
  vi.useFakeTimers({
    toFake: ["setTimeout", "clearTimeout", "Date"],
    shouldAdvanceTime: true,
  });
};
export const cleanupAll = async (): Promise<void> => {
  vi.useRealTimers();
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
};
export const pass = (ms: number): Promise<unknown> =>
  vi.advanceTimersByTimeAsync(ms);
export const idle = async (steps = 40): Promise<void> => {
  for (let i = 0; i < steps; i++) {
    await pass(1);
    await new Promise((resolve) => setImmediate(resolve));
  }
};
export const until = async (
  done: () => boolean,
  steps = 60,
  ms = 20,
): Promise<boolean> => {
  for (let i = 0; i < steps && !done(); i++) {
    await pass(ms);
    await new Promise((resolve) => setImmediate(resolve));
  }
  return done();
};
export const settleAuto = async (): Promise<void> => {
  await pass(PAUSE_MS + 200);
  await idle(80);
};

export const reason = (status: number): string =>
  status === 403
    ? "You can view this note but not change it."
    : status === 507
      ? "There isn't enough storage space."
      : "You can no longer open this note.";

export interface Gate {
  readonly wait: Promise<void>;
  readonly entered: Promise<void>;
  release(): void;
  enter(): void;
}
export const gate = (): Gate => {
  let release = (): void => undefined;
  let enter = (): void => undefined;
  const wait = new Promise<void>((resolve) => {
    release = resolve;
  });
  const entered = new Promise<void>((resolve) => {
    enter = resolve;
  });
  return { wait, entered, release, enter };
};

export type PutResult = "ok" | "lost" | "drop" | "full" | 403 | 404;
export type PutStep =
  PutResult | { readonly hold: Gate; readonly then: PutResult };
export interface Scripted {
  readonly attempts: number;
}
export function script(
  server: NotesServer,
  steps: readonly PutStep[],
  extra?: (
    method: string,
    path: string,
    init: RequestInit,
    go: () => Promise<Response>,
  ) => Promise<Response> | undefined,
): Scripted {
  let attempts = 0;
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      const method = (init.method ?? "GET").toUpperCase();
      const go = (): Promise<Response> => api.fetch(path, init);
      const elsewhere = extra?.(method, path, init, go);
      if (elsewhere) return elsewhere;
      if (!isGardenPut(method, path)) return go();
      const step = steps[Math.min(attempts, steps.length - 1)] ?? "ok";
      attempts += 1;
      const hold = typeof step === "object" ? step.hold : undefined;
      const result = typeof step === "object" ? step.then : step;
      if (hold) {
        hold.enter();
        await hold.wait;
      }
      if (result === "ok") return go();
      if (result === "lost") {
        await go();
        throw new TypeError("Failed to fetch");
      }
      if (result === "drop") throw new TypeError("Failed to fetch");
      if (result === "full")
        return problem(507, "urn:stube:problem:insufficient-storage", "Full");
      return problem(
        result,
        result === 403
          ? "urn:stube:problem:forbidden"
          : "urn:stube:problem:not-found",
        "Refused",
      );
    },
  };
  return {
    get attempts() {
      return attempts;
    },
  };
}

export const garden = (): NotesServer => {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: BASE,
    version: 1,
  });
  return server;
};
const isGardenPut = (method: string, path: string): boolean =>
  method === "PUT" &&
  path.endsWith("/content") &&
  path.includes(pathId(GARDEN));
export const gardenFiles = (server: NotesServer): [string, string][] =>
  [...server.files.values()]
    .filter(({ name }) => name.startsWith("Garden"))
    .map(({ name, text }): [string, string] => [name, text])
    .sort(([a], [b]) => a.localeCompare(b));
export const gardenWrites = (server: NotesServer) =>
  server.writes
    .filter(({ method, path }) => isGardenPut(method, path))
    .map(({ key, ifMatch, text, replay }) => ({ key, ifMatch, text, replay }));
const label = (text: string): string =>
  text === MINE
    ? "MINE"
    : text === BASE
      ? "BASE"
      : text === TICKED
        ? "TICKED"
        : text === SAME_LINE
          ? "SAME"
          : text === OTHER_LINE
            ? "OTHER"
            : text === MINE_OTHER_LINE
              ? "MINE_OTHER"
              : "?";
export const writeLines = (server: NotesServer): string[] =>
  gardenWrites(server).map(
    ({ ifMatch, text, replay }) =>
      `${ifMatch ?? "?"} ${label(text)} ${replay ? "replay" : "write"}`,
  );

export const warnings = (app: ReturnType<typeof openNotes>): string =>
  [
    ...app.calls.toast.map(({ message }) => message),
    app.ui.queryByRole("alert")?.textContent ?? "",
    app.el.querySelector(".said")?.textContent ?? "",
  ]
    .filter(Boolean)
    .join(" | ");
export const expectUndoWarning = (
  app: ReturnType<typeof openNotes>,
  status: number,
): void => {
  const said = warnings(app);
  expect(said.split(reason(status)).length - 1).toBe(1);
  expect(said).toMatch(/undo/i);
  expect(said).not.toContain("Nothing was saved");
};

export async function open(server: NotesServer) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  return { ...app, server, area };
}

export async function switchTo(
  ui: ReturnType<typeof openNotes>["ui"],
  name: string,
): Promise<HTMLElement> {
  fireEvent.click(ui.getByRole("treeitem", { name }));
  await pass(100);
  return ui.findByRole("textbox", { name: `Text of ${name}` });
}
