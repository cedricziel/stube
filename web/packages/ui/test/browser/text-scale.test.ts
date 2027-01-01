import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { afterEach, expect, it } from "vitest";
import { Initial, Tabs, TextField } from "../../src/index.ts";
import { largeText } from "../large-text.ts";

const STYLES = {
  display: [32, 1.25],
  title: [22, 1.2727],
  heading: [17, 1.4118],
  body: [15, 1.4667],
  "body-touch": [16, 1.5],
  "body-strong": [15, 1.4667],
  label: [14, 1.4286],
  meta: [13, 1.3846],
  code: [13, 1.5385],
} as const;

/** The size and the line height that the browser gives each text style. */
const drawn = () => {
  const probe = document.body.appendChild(document.createElement("p"));
  const sizes = Object.keys(STYLES).map((name) => {
    probe.style.font = `var(--type-${name})`;
    const { fontSize, lineHeight } = getComputedStyle(probe);
    return [name, parseFloat(fontSize), parseFloat(lineHeight)] as const;
  });
  probe.remove();
  return sizes;
};

const show = () => {
  render(TextField, { label: "Name", value: "Gjxy" });
  render(Tabs, {
    tabs: [{ id: "one", label: "Gjxy" }],
    label: "Parts",
    selected: "one",
    panel: createRawSnippet(() => ({ render: () => "<p>One</p>" })),
  });
  return [screen.getByLabelText("Name"), screen.getByRole("tab")];
};

afterEach(() => {
  document.documentElement.style.removeProperty("--text-scale");
});

it("text_is_the_same_at_the_normal_size", () => {
  for (const scale of [undefined, 1]) {
    if (scale) largeText(scale);
    for (const [name, size, line] of drawn()) {
      const [normal, ratio] = STYLES[name as keyof typeof STYLES];
      expect(size, name).toBe(normal);
      expect(line, name).toBeCloseTo(normal * ratio, 2);
    }
    for (const part of show()) {
      const { minHeight } = getComputedStyle(part);
      expect(part.getBoundingClientRect().height).toBe(parseFloat(minHeight));
      part.remove();
    }
  }
});

it("text_and_fields_grow_with_the_text_scale", () => {
  largeText(2);
  for (const [name, size, line] of drawn()) {
    const [normal, ratio] = STYLES[name as keyof typeof STYLES];
    expect(size, name).toBe(2 * normal);
    expect(line, name).toBeCloseTo(2 * normal * ratio, 2);
  }
  for (const part of show()) {
    const { lineHeight } = getComputedStyle(part);
    // Whole pixels: the browser rounds what it reports.
    expect(part.clientHeight).toBeGreaterThanOrEqual(
      Math.floor(parseFloat(lineHeight)),
    );
  }
});

it("small_text_shrinks_no_control", () => {
  const normal = show().map((part) => {
    const { height } = part.getBoundingClientRect();
    part.remove();
    return height;
  });
  largeText(0.85);
  expect(show().map((part) => part.getBoundingClientRect().height)).toEqual(
    normal,
  );
  const sizes = Object.fromEntries(drawn().map(([name, size]) => [name, size]));
  expect(sizes["body"]).toBe(12.75);
  expect(sizes["body-touch"]).toBe(16);
});

it("the_letter_of_a_person_stays_inside_its_circle", () => {
  const { container } = render(Initial, { name: "Wanda" });
  const circle = container.querySelector<HTMLElement>(".initial");
  if (!circle) throw new Error("no circle");
  const sizes = [0.85, 1, 1.25, 2].map((scale) => {
    largeText(scale);
    const range = document.createRange();
    range.selectNodeContents(circle);
    const letter = range.getBoundingClientRect();
    const { width, height } = circle.getBoundingClientRect();
    expect(width).toBe(height);
    // The corners of the letter as well: the circle is round.
    const font = parseFloat(getComputedStyle(circle).fontSize);
    expect(Math.hypot(letter.width, 0.75 * font)).toBeLessThanOrEqual(width);
    return width;
  });
  // It never outgrows the 44 px button it stands in.
  expect(sizes).toEqual([32, 32, 40, 44]);
});
