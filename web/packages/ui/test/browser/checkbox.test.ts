import { render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import "../../../tokens/dist/tokens.css";
import Checkbox from "../../src/Checkbox.svelte";
import { swatches } from "../../src/types.ts";
import { axeViolations } from "../axe.ts";
import { session } from "./touch.ts";

const root = document.documentElement;
afterEach(() => {
  delete root.dataset["theme"];
});

/** How light a colour is, as WCAG measures contrast. */
function light(colour: string): number {
  const [r = 0, g = 0, b = 0] = (colour.match(/[\d.]+/g) ?? []).map((part) => {
    const share = Number(part) / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a: string, b: string): number {
  const [low = 0, high = 0] = [light(a), light(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

describe("Checkbox with a colour", () => {
  it.each(["light", "dark"])(
    "shows a colour and keeps the tick readable: %s",
    async (theme) => {
      root.dataset["theme"] = theme;
      const seen = new Set<string>();
      for (const swatch of swatches) {
        const { container, unmount } = render(Checkbox, {
          label: "Club",
          swatch,
          checked: true,
        });
        const box = screen.getByRole("checkbox", { name: "Club" });
        const ground = getComputedStyle(box).backgroundColor;
        const tick = getComputedStyle(box, "::after").borderBottomColor;
        expect(contrast(tick, ground)).toBeGreaterThanOrEqual(4.5);
        seen.add(ground);
        expect(await axeViolations(container)).toEqual([]);
        // The edge keeps the colour, and the box is empty.
        box.click();
        expect(getComputedStyle(box).borderTopColor).toBe(ground);
        expect(getComputedStyle(box).backgroundColor).not.toBe(ground);
        unmount();
      }
      expect(seen.size).toBe(swatches.length);
    },
  );

  const touch = (enabled: boolean) =>
    session().send("Emulation.setTouchEmulationEnabled", {
      enabled,
      ...(enabled ? { maxTouchPoints: 1 } : {}),
    });

  it("is large enough for a finger", async () => {
    await touch(true);
    try {
      render(Checkbox, { label: "Club", swatch: "red" });
      const label = screen.getByText("Club").getBoundingClientRect();
      expect(label.height).toBeGreaterThanOrEqual(44);
    } finally {
      await touch(false);
    }
  });

  it("keeps its colour and its place without words", async () => {
    await touch(true);
    try {
      const { container } = render(Checkbox, {
        label: "Club",
        swatch: "red",
        hideLabel: true,
        checked: true,
      });
      const box = screen.getByRole("checkbox", { name: "Club" });
      box.style.setProperty("outline-color", "var(--swatch-red)");
      const { backgroundColor, outlineColor } = getComputedStyle(box);
      expect(backgroundColor).toBe(outlineColor);
      // The line of words that the coloured box lines up with is not there.
      const row = container.querySelector(".row");
      const at = box.getBoundingClientRect();
      expect(at.top).toBe(row?.getBoundingClientRect().top);
      expect(
        document.elementFromPoint(at.right + 11, at.top + at.height / 2),
      ).toBe(box);
    } finally {
      await touch(false);
    }
  });
});
