import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import { ALBUMS_PATH } from "../../src/albums.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
  });

describe("The maker's shared links on a phone", () => {
  it("leaves_phone_backups_out", async () => {
    await page.viewport(390, 844);
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
      route: ALBUMS_PATH,
    });
    ctx.api.fetch = () =>
      Promise.resolve(
        json({ items: [], reports: [], buckets: [], next_cursor: null }),
      );
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const backups = () =>
      screen.queryByRole("button", { name: /Phone backups/ });
    await waitFor(() => {
      expect(backups()).not.toBeNull();
    });

    await userEvent.click(screen.getByRole("button", { name: "Shared links" }));
    await screen.findByText("No shared links");

    expect(backups()).toBeNull();
  });
});
