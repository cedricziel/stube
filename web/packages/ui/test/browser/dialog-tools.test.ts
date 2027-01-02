import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import ToolsDialogHarness from "./ToolsDialogHarness.svelte";

afterEach(async () => {
  cleanup();
  await page.viewport(1280, 800);
});

const box = (name: string): DOMRect =>
  screen.getByRole("button", { name }).getBoundingClientRect();

it.each([
  ["a short title", "Harbour"],
  ["a long title", "A picture with a name that goes on for a while ".repeat(6)],
])("tools_stand_between_%s_and_the_corner", async (_, title) => {
  await page.viewport(800, 600);
  render(ToolsDialogHarness, { title });
  const heading = screen.getByRole("heading").getBoundingClientRect();
  const [info, download, close, content] = [
    box("Info"),
    box("Download"),
    box("Close"),
    box("Content"),
  ];
  expect(heading.right).toBeLessThanOrEqual(info.left);
  expect(info.right).toBeLessThanOrEqual(download.left);
  expect(download.right).toBeLessThanOrEqual(close.left);
  expect(info.top).toBe(download.top);
  expect(Math.max(info.bottom, close.bottom)).toBeLessThanOrEqual(content.top);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(800);
});
