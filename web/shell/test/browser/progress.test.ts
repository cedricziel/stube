import "@stube/tokens/tokens.css";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { Progress } from "../../src/context/progress.ts";
import ProgressTray from "../../src/dock/ProgressTray.svelte";
import { windowsFixture } from "../fixtures.ts";
import TrayBottomBar from "./TrayBottomBar.svelte";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  await page.viewport(1280, 800);
});

const names: Record<string, string> = { files: "Files", notes: "Notes" };
const moduleName = (id: string): string => names[id] ?? id;

function showTray(progress = new Progress()) {
  const view = mount(ProgressTray, {
    target: document.body,
    props: { progress, moduleName },
  });
  cleanup.push(() => unmount(view));
  flushSync();
  return progress;
}

const button = (): HTMLButtonElement | null =>
  document.querySelector("button[aria-label^='Tasks']");
const tray = (): HTMLButtonElement => {
  const found = button();
  if (!found) throw new Error("no tasks button");
  return found;
};

describe("progress tray", () => {
  it("tray_button_only_while_task_runs_without_notifications", () => {
    const progress = showTray();
    expect(button()).toBeNull();

    progress.report("files", "files-upload", {
      label: "Uploading 2 files",
      done: 1,
      total: 4,
    });
    flushSync();
    expect(button()?.getAttribute("aria-label")).toBe("Tasks, 1 running");

    progress.report("notes", "sync", {
      label: "Syncing",
      done: 0,
      total: null,
    });
    flushSync();
    expect(button()?.getAttribute("aria-label")).toBe("Tasks, 2 running");

    progress.report("files", "files-upload", null);
    progress.report("notes", "sync", null);
    flushSync();
    expect(button()).toBeNull();
  });

  it("popover_lists_each_task_with_its_module_and_a_bar", async () => {
    const progress = showTray();
    progress.report("files", "files-upload", {
      label: "Uploading 2 files",
      done: 1,
      total: 4,
    });
    progress.report("notes", "sync", {
      label: "Syncing",
      done: 7,
      total: null,
    });
    flushSync();

    await userEvent.click(tray());

    const dialog = page.getByRole("dialog", { name: "Running tasks" });
    await expect.element(dialog).toBeVisible();
    const rows = [...document.querySelectorAll("[role=dialog] li")].map((li) =>
      li.textContent.replace(/\s+/g, " ").trim(),
    );
    expect(rows).toEqual(["Files Uploading 2 files 25%", "Notes Syncing"]);
    const bars = [...document.querySelectorAll("[role=progressbar]")];
    expect(
      bars.map((bar) => [
        bar.getAttribute("aria-label"),
        bar.getAttribute("aria-valuenow"),
      ]),
    ).toEqual([
      ["Uploading 2 files", "25"],
      ["Syncing", null],
    ]);
  });

  it("updates_an_open_popover_and_drops_ended_tasks", async () => {
    const progress = showTray();
    progress.report("files", "files-upload", {
      label: "Uploading",
      done: 1,
      total: 4,
    });
    flushSync();
    await userEvent.click(tray());

    progress.report("files", "files-upload", {
      label: "Uploading",
      done: 3,
      total: 4,
    });
    flushSync();
    await vi.waitFor(() => {
      expect(
        document
          .querySelector("[role=progressbar]")
          ?.getAttribute("aria-valuenow"),
      ).toBe("75");
    });

    progress.report("files", "files-upload", null);
    flushSync();
    expect(button()).toBeNull();
    expect(document.querySelector("[role=progressbar]")).toBeNull();
  });

  it("last_task_returns_focus_to_the_dock_only_if_the_tray_had_it", async () => {
    const progress = new Progress();
    const view = mount(TrayBottomBar, {
      target: document.body,
      props: { windows: windowsFixture(), progress },
    });
    cleanup.push(() => unmount(view));
    const task = { label: "Uploading", done: 1, total: 4 };
    progress.report("files", "upload", task);
    flushSync();
    await userEvent.click(tray());
    expect(document.activeElement).toBe(tray());

    progress.report("files", "upload", null);
    flushSync();
    await vi.waitFor(() => {
      expect(document.activeElement?.getAttribute("aria-label")).toBe(
        "Launcher",
      );
    });

    progress.report("files", "upload", task);
    flushSync();
    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    progress.report("files", "upload", null);
    flushSync();
    await new Promise(requestAnimationFrame);
    expect(document.activeElement).toBe(field);
  });

  it("button_is_a_touch_target_and_its_popover_fits_the_phone_in_the_bottom_bar", async () => {
    await page.viewport(390, 844);
    const progress = new Progress();
    progress.report("files", "files-upload", {
      label: "Uploading",
      done: 1,
      total: 4,
    });
    const view = mount(TrayBottomBar, {
      target: document.body,
      props: { windows: windowsFixture(), progress },
    });
    cleanup.push(() => unmount(view));
    flushSync();

    const { width, height } = tray().getBoundingClientRect();
    expect(Math.min(width, height)).toBeGreaterThanOrEqual(44);

    await userEvent.click(tray());
    const popover = document.querySelector("[role=dialog]");
    const box = popover?.getBoundingClientRect();
    expect(box?.left).toBeGreaterThanOrEqual(0);
    expect(box?.right).toBeLessThanOrEqual(window.innerWidth);
    expect(box?.bottom).toBeLessThanOrEqual(window.innerHeight);
  });
});
