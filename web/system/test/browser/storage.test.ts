import { screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { openAdmin, storage } from "../admin/fixtures.ts";

describe("Admin: storage in a browser", () => {
  it("sorts the quota table from the keyboard", async () => {
    openAdmin({ route: "/storage", api: storage });
    await screen.findByText("Ada Lovelace");

    const used = screen.getByRole("button", { name: "Used" });
    used.focus();
    expect(document.activeElement).toBe(used);
    await userEvent.keyboard("{Enter}");
    expect(
      screen
        .getByRole("columnheader", { name: "Used" })
        .getAttribute("aria-sort"),
    ).toBe("ascending");
    await userEvent.keyboard(" ");
    expect(
      screen
        .getByRole("columnheader", { name: "Used" })
        .getAttribute("aria-sort"),
    ).toBe("descending");
  });

  it("opens the quota dialog from a row action", async () => {
    openAdmin({ route: "/storage", api: storage });
    await screen.findByText("Ada Lovelace");

    const action = screen.getByRole("button", {
      name: "Change quota of Ada Lovelace",
    });
    action.focus();
    await userEvent.keyboard("{Enter}");
    const dialog = screen.getByRole("dialog", {
      name: "Quota of Ada Lovelace",
    });
    expect(dialog).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Quota in GB" })).toHaveProperty(
      "value",
      "50",
    );
  });
});
