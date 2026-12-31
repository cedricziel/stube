import { cleanup, fireEvent } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";

import { Fake } from "./fake";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2027-03-17T10:00:00"));
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

test.each([
  [960, 680],
  [1180, 860],
])("a month of six weeks fits a window of %i by %i", async (width, height) => {
  await page.viewport(width, height);
  const fake = new Fake();
  const view = fake.open();
  // As high as the window that the shell would give it.
  view.container.style.height = `${String(height)}px`;
  const next = await view.findByRole("button", { name: "Next month" });
  await fireEvent.click(next);
  await fireEvent.click(next);
  expect(view.container.querySelectorAll("tbody tr")).toHaveLength(6);
  const table = view.container.querySelector("table") as HTMLElement;
  // No row is cut off. A list below the month is reached by scrolling.
  expect(table.getBoundingClientRect().bottom).toBeLessThanOrEqual(height);
  // Beside the list it leaves no large gap under it.
  if (width > 1000)
    expect(table.getBoundingClientRect().bottom).toBeGreaterThan(height - 40);
});
