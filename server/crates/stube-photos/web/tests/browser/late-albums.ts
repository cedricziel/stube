import { expect } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";

const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
  });

export const navButton = (label: string) =>
  [
    ...document.querySelectorAll<HTMLButtonElement>(
      "nav[data-photos-sections] button",
    ),
  ].find((button) => button.textContent.trim() === label);

/** A phone-wide window where the Albums tab was chosen by keyboard and its screen is not there yet. */
export async function chooseAlbumsBeforeItsScreen(
  mounted: (() => void)[],
): Promise<void> {
  await page.viewport(390, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  ctx.api.fetch = (path) =>
    Promise.resolve(
      json(
        path.includes("/timeline/buckets")
          ? { buckets: [] }
          : { items: [], next_cursor: null },
      ),
    );
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(navButton("Albums")).toBeDefined();
  });
  navButton("Albums")?.focus();
  await userEvent.keyboard("{Enter}");
  // Neither title line has tabs while the screen is on its way.
  await waitFor(() => {
    expect(navButton("Albums")).toBeUndefined();
  });
}
