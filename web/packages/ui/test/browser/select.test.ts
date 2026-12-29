import "../../../tokens/dist/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { expect, it } from "vitest";
import { Select } from "../../src/index.ts";

const show = (label: string, style: string): HTMLElement => {
  const { container } = render(Select, {
    label: "Calendar",
    options: [{ value: "one", label }],
    value: "one",
  });
  container.style.cssText = style;
  return screen.getByRole("combobox");
};
const height = (box: HTMLElement): number => box.getBoundingClientRect().height;
const LARGE = "inline-size: 200px; --type-body: 400 28px/1.4286 sans-serif";

it("one_line_keeps_the_size", () => {
  const box = show("Private", "inline-size: 200px");
  // The page sets this for everything.
  box.style.boxSizing = "border-box";
  expect(height(box)).toBe(36);
});

it("two_lines_of_large_text_are_not_cut", () => {
  const box = show("Household, seen by all", LARGE);
  expect(height(box)).toBeGreaterThanOrEqual(80);
  expect(box.scrollHeight - box.clientHeight).toBe(0);
});

it("one_long_word_stays_inside", () => {
  const box = show("Donaudampfschifffahrtsgesellschaft", LARGE);
  expect(box.scrollWidth - box.clientWidth).toBe(0);
  const icon = box.querySelector("svg")?.getBoundingClientRect();
  expect(icon?.width).toBeGreaterThanOrEqual(16);
});

it("a_row_does_not_stretch_it", () => {
  const box = show("Private", "display: flex; block-size: 200px");
  box.style.boxSizing = "border-box";
  expect(height(box)).toBe(36);
});
