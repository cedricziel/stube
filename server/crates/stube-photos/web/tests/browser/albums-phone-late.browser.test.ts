import { afterEach, describe, expect, it, vi } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { chooseAlbumsBeforeItsScreen, navButton } from "./late-albums.ts";

/** The Albums screen is fetched when it is first wanted; here it arrives when the test says so. */
const late = vi.hoisted(() => {
  const held = { arrive: (): void => undefined };
  const gate = new Promise<void>((resolve) => {
    held.arrive = () => {
      resolve();
    };
  });
  (globalThis as { heldParts?: string[] }).heldParts = ["../src/Albums.svelte"];
  return {
    gate,
    arrive: () => {
      held.arrive();
    },
  };
});
vi.mock("../../src/Albums.svelte", async (original) => {
  await late.gate;
  return original();
});

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

describe("Photos tabs while the Albums screen is on its way", () => {
  it("the_chosen_tab_gets_the_focus_when_the_screen_arrives", async () => {
    await chooseAlbumsBeforeItsScreen(mounted);
    late.arrive();

    await waitFor(() => {
      expect(navButton("Albums")).toBeDefined();
      expect(document.activeElement).toBe(navButton("Albums"));
    });
  });
});
