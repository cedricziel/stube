import { describe, expect, it } from "vitest";
import { filesFixture, manifestFixture, shellFixture } from "./fixtures.ts";

const notes = (() => {
  const files = filesFixture();
  return { ...files, id: "notes" };
})();

/** A shell whose manifest has Files and Notes, and a context for each module's window. */
function shellWithTwoModules() {
  const { shell } = shellFixture(() => Promise.resolve(new Response()), {
    manifest: {
      ...manifestFixture,
      modules: [filesFixture(), notes],
    },
  });
  const context = (module: typeof notes) => {
    const id = shell.windows.open(module, { newWindow: true }) ?? "";
    const controller = new AbortController();
    return {
      id,
      ctx: shell.context(id, controller.signal),
      end: () => {
        controller.abort();
      },
    };
  };
  return { shell, files: context(filesFixture()), notes: context(notes) };
}

describe("ctx.progress in the shell", () => {
  it("task_survives_window_close", async () => {
    const { shell, files } = shellWithTwoModules();
    files.ctx.progress("files-upload", {
      label: "Uploading 2 files",
      done: 10,
      total: 40,
    });

    files.end();
    await shell.windows.close(files.id);
    // An upload in module scope keeps reporting through the context of the closed window.
    files.ctx.progress("files-upload", {
      label: "Uploading 2 files",
      done: 20,
      total: 40,
    });

    expect(shell.progress.tasks).toEqual([
      {
        module: "files",
        id: "files-upload",
        label: "Uploading 2 files",
        done: 20,
        total: 40,
      },
    ]);
  });

  it("null_removes_entry", () => {
    const { shell, files } = shellWithTwoModules();
    files.ctx.progress("files-upload", {
      label: "Uploading",
      done: 1,
      total: 2,
    });
    files.ctx.progress("other", { label: "Other", done: 0, total: null });

    files.ctx.progress("files-upload", null);

    expect(shell.progress.tasks.map((task) => task.id)).toEqual(["other"]);
    // Ending a task that is not there changes nothing.
    files.ctx.progress("missing", null);
    expect(shell.progress.tasks.map((task) => task.id)).toEqual(["other"]);
  });

  it("indeterminate_without_total", () => {
    const { shell, files } = shellWithTwoModules();
    files.ctx.progress("scan", { label: "Scanning", done: 12, total: null });
    files.ctx.progress("bad-total", {
      label: "Bad",
      done: 3,
      total: Number.NaN,
    });

    expect(shell.progress.tasks.map((task) => task.total)).toEqual([
      null,
      null,
    ]);
  });

  it("keeps_done_within_zero_and_total", () => {
    const { shell, files } = shellWithTwoModules();
    files.ctx.progress("over", { label: "Over", done: 9, total: 4 });
    files.ctx.progress("under", { label: "Under", done: -2, total: 4 });
    files.ctx.progress("nan", { label: "NaN", done: Number.NaN, total: 4 });

    expect(shell.progress.tasks.map((task) => task.done)).toEqual([4, 0, 0]);
  });

  it("entries_are_keyed_by_module_and_id", () => {
    const { shell, files, notes: second } = shellWithTwoModules();
    files.ctx.progress("sync", { label: "Files sync", done: 1, total: 2 });
    second.ctx.progress("sync", { label: "Notes sync", done: 2, total: 4 });
    files.ctx.progress("sync", { label: "Files sync", done: 2, total: 2 });

    expect(shell.progress.tasks.map((t) => [t.module, t.id, t.done])).toEqual([
      ["files", "sync", 2],
      ["notes", "sync", 2],
    ]);

    second.ctx.progress("sync", null);
    expect(shell.progress.tasks.map((task) => task.module)).toEqual(["files"]);
  });

  it("a_second_shell_starts_without_tasks", () => {
    const first = shellWithTwoModules();
    first.files.ctx.progress("files-upload", {
      label: "Uploading",
      done: 1,
      total: 2,
    });

    const second = shellWithTwoModules();

    expect(first.shell.progress.tasks).toHaveLength(1);
    expect(second.shell.progress.tasks).toEqual([]);
  });

  it("subscribers_hear_every_change_until_they_leave", () => {
    const { shell, files } = shellWithTwoModules();
    let calls = 0;
    const stop = shell.progress.subscribe(() => {
      calls += 1;
    });
    files.ctx.progress("a", { label: "A", done: 0, total: 1 });
    files.ctx.progress("a", null);
    stop();
    files.ctx.progress("a", { label: "A", done: 0, total: 1 });

    expect(calls).toBe(2);
  });
});
