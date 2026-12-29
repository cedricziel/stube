import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { syncLocation } from "../../src/desktop/deeplink.ts";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const done: (() => unknown)[] = [];
let start = "";
beforeEach(() => (start = location.href));
afterEach(() => {
  for (const undo of done.splice(0).reverse()) undo();
  history.replaceState(null, "", start);
});

it("effects_of_two_windows_that_set_their_titles_settle", () => {
  const windows = windowsFixture();
  const files = filesFixture();
  if (!files.bundle) throw new Error("fixture has no bundle");
  const module = {
    ...files,
    bundle: { ...files.bundle, windows: { multi: true } },
  };
  windows.open(module);
  windows.open(module, { newWindow: true });
  done.push(syncLocation(windows, window));

  const names = $state(["Garden", "Kitchen"]);
  const runs = [0, 0];
  done.push(
    $effect.root(() => {
      for (const [i, { id }] of windows.entries().entries())
        $effect(() => {
          runs[i] = (runs[i] ?? 0) + 1;
          windows.setTitle(id, names[i] ?? "");
        });
    }),
  );
  flushSync();
  expect(runs).toEqual([1, 1]);

  names[1] = "Cellar";
  flushSync();
  expect(runs).toEqual([1, 2]);
  expect(windows.entries().map(({ title }) => title)).toEqual([
    "Garden",
    "Cellar",
  ]);
  expect(document.title).toBe("Cellar · Stube");
});
