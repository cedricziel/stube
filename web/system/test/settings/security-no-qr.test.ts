// @vitest-environment jsdom
import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { openSettings } from "./fixtures.ts";

// The drawing code loads only on request; here it does not arrive.
vi.mock("uqr", () => {
  throw new Error("Failed to fetch dynamically imported module");
});

describe("Settings: security without the QR code", () => {
  it("key_and_link_work_when_the_code_cannot_be_drawn", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/security",
      api: {
        "GET /api/v1/me/passkeys": { items: [] },
        "GET /api/v1/me/recovery-codes": { unused: true },
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Set up a password" }),
    );
    expect(
      screen.getByRole<HTMLInputElement>("textbox", { name: "Setup key" })
        .value,
    ).not.toBe("");
    expect(
      screen.getByRole("link", { name: "Open in an authenticator app" }),
    ).toBeTruthy();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
