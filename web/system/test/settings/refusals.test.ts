import type { MountHandle } from "@stube/sdk";
import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { loadTexts } from "../../src/texts/index.ts";
import { ACCOUNT, club, home, openSettings, problem } from "./fixtures.ts";

let handle: MountHandle | undefined;
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  await loadTexts("en");
});

describe("Settings: refusals in the reader's language", () => {
  it.each([
    ["en", "Username", "Save", "That username is taken. Choose another one."],
    [
      "de",
      "Benutzername",
      "Speichern",
      "Dieser Benutzername ist vergeben. Wähle einen anderen.",
    ],
    [
      "de-x-formal",
      "Benutzername",
      "Speichern",
      "Dieser Benutzername ist vergeben. Wählen Sie einen anderen.",
    ],
  ])(
    "a_taken_username_shows_at_the_field: %s",
    async (locale, field, save, said) => {
      const user = userEvent.setup();
      handle = await openSettings({
        route: "/profile",
        session: { locale },
        api: {
          "PATCH /api/v1/me": problem(
            409,
            "urn:stube:problem:conflict",
            "Conflict",
            { detail: "the username is taken" },
          ),
        },
      }).handle;
      const username = await screen.findByRole("textbox", { name: field });
      await user.clear(username);
      await user.type(username, "grace");
      await user.click(screen.getByRole("button", { name: save }));

      expect(await screen.findByText(said)).toBeTruthy();
      expect(username.getAttribute("aria-invalid")).toBe("true");
      expect(screen.queryByRole("alert")?.textContent ?? "").not.toContain(
        "the username is taken",
      );
    },
  );

  it.each([
    [
      "en",
      "Leave Lovelace",
      "Leave household",
      "Every household needs an owner. Make someone else an owner first, then try again.",
    ],
    [
      "de",
      "Lovelace verlassen",
      "Haushalt verlassen",
      "Jeder Haushalt braucht eine Haushaltsleitung. Gib sie zuerst auch jemand anderem und versuche es dann noch einmal.",
    ],
    [
      "de-x-formal",
      "Lovelace verlassen",
      "Haushalt verlassen",
      "Jeder Haushalt braucht eine Haushaltsleitung. Geben Sie sie zuerst auch jemand anderem und versuchen Sie es dann noch einmal.",
    ],
  ])(
    "a_household_left_without_an_owner_says_what_to_do: %s",
    async (locale, leave, confirm, said) => {
      const user = userEvent.setup();
      handle = await openSettings({
        route: "/households",
        session: { locale },
        api: {
          "GET /api/v1/me/households": { items: [home, club] },
          [`DELETE /api/v1/household/members/${ACCOUNT}`]: problem(
            409,
            "urn:stube:problem:conflict",
            "Conflict",
            {
              detail: "the household would be left without an owner",
              household_id: "stube:core:household:x",
            },
          ),
        },
      }).handle;
      await user.click(await screen.findByRole("button", { name: leave }));
      const dialog = within(await screen.findByRole("dialog"));
      await user.click(dialog.getByRole("button", { name: confirm }));

      expect((await dialog.findByRole("alert")).textContent.trim()).toBe(said);
    },
  );
});
