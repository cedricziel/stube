import { screen } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { describe, expect, it } from "vitest";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
import { openSettings } from "../settings/fixtures.ts";

describe("The setup key on a phone", () => {
  it("is_readable_in_full_at_390", async () => {
    const { el } = openSettings({
      route: "/security",
      api: {
        "GET /api/v1/me/passkeys": { items: [] },
        "GET /api/v1/me/recovery-codes": { unused: true },
      },
    });
    el.style.cssText = "width: 390px; height: 720px";
    await userEvent.click(
      await screen.findByRole("button", { name: "Set up a password" }),
    );

    const key = screen
      .getByRole("group", { name: "Setup key" })
      .querySelector("code");
    if (!key) throw new Error("no key");
    expect(key.textContent).toMatch(/^([A-Z2-7]{4} ){7}[A-Z2-7]{4}$/);
    expect(key.scrollWidth).toBeLessThanOrEqual(key.clientWidth);
    expect(key.getBoundingClientRect().right).toBeLessThanOrEqual(
      el.getBoundingClientRect().right,
    );
  });
});
