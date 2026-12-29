import "../../../tokens/dist/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { Button } from "../../src/index.ts";
import { text } from "../snippet.ts";

const button = (): HTMLElement => screen.getByRole("button");
const size = (): number[] => {
  const { height } = button().getBoundingClientRect();
  return [height, button().scrollHeight - button().clientHeight];
};

describe("The height of a button", () => {
  it.each([
    ["sm", 28],
    ["md", 36],
    ["lg", 44],
  ] as const)("one_line_keeps_the_size %s", (name, height) => {
    render(Button, { children: text("Save"), size: name });
    expect(size()).toEqual([height, 0]);
  });

  it.each(["sm", "md", "lg"] as const)(
    "two_lines_of_large_text_are_not_cut %s",
    (name) => {
      const { container } = render(Button, {
        children: text("Move to Private"),
        size: name,
      });
      container.style.cssText =
        "inline-size: 150px; --type-label: 550 28px/1.4286 var(--font-sans)";
      const [height, cut] = size();
      expect(height).toBeGreaterThanOrEqual(80);
      expect(cut).toBe(0);
    },
  );

  it("a_row_does_not_stretch_it", () => {
    const { container } = render(Button, { children: text("Save") });
    container.style.cssText = "display: flex; block-size: 200px";
    expect(size()[0]).toBe(36);
  });
});
