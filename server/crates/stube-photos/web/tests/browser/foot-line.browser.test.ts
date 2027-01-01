import { render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { expect, it } from "vitest";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import FootLine from "../../src/FootLine.svelte";

it("keeps the longest line on one line in the sidebar", () => {
  const { container } = render(FootLine, {
    onclick: () => undefined,
    children: createRawSnippet(() => ({
      render: () => "<span>Import an exported library</span>",
    })),
  });
  // The sidebar's width, less its padding.
  container.style.width = "199px";
  const line = screen.getByRole("button");
  const one = Number.parseFloat(getComputedStyle(line).minHeight);
  expect(line.getBoundingClientRect().height).toBe(one);
});
