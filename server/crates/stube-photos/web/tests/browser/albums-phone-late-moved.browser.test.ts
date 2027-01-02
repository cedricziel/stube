import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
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

// Held back only until the test says so, not for as long as its first load takes.
beforeAll(async () => {
  await vi.importActual("../../src/Albums.svelte");
}, 60_000);

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

describe("Somebody who moved on while the Albums screen was on its way", () => {
  it("keeps_their_place_when_the_screen_arrives", async () => {
    await chooseAlbumsBeforeItsScreen(mounted);
    const elsewhere = document.createElement("button");
    document.body.append(elsewhere);
    elsewhere.focus();
    late.arrive();

    await waitFor(() => {
      expect(navButton("Albums")).toBeDefined();
    });
    expect(document.activeElement).toBe(elsewhere);
  });
});
