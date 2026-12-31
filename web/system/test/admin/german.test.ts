import type { MountHandle } from "@stube/sdk";
import type { TestContextOptions } from "@stube/sdk/testing";
import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { adminTexts, loadAdminTexts } from "../../src/texts/admin/index.ts";
import { loadTexts } from "../../src/texts/index.ts";
import { axeViolations } from "../axe.ts";
import { sayingDu } from "../../../packages/ui/test/german.ts";
import { members, openAdmin, problem, storage } from "./fixtures.ts";

const ADA = members.items[2]?.id ?? "";

let handle: MountHandle | undefined;
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  await loadTexts("en");
  await loadAdminTexts("en");
});

async function openGerman(options: TestContextOptions, locale = "de") {
  const opened = openAdmin({
    ...options,
    session: { ...options.session, locale },
  });
  handle = await opened.handle;
  return opened;
}

const module = (id: string, name: string, names?: Record<string, string>) => ({
  id,
  name,
  ...(names && { names }),
  version: "0.1.0",
  enabled: false,
  protocols: [],
});

describe("Admin in German", () => {
  it("opens in German and says so", async () => {
    const { el } = await openGerman({
      route: "/members",
      api: { "GET /api/v1/household/members": members },
    });

    expect(
      await screen.findByRole("heading", { name: "Mitglieder" }),
    ).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Verwaltung" })).toBeTruthy();
    expect(
      await screen.findByRole("button", { name: "Ada Lovelace entfernen" }),
    ).toBeTruthy();
    expect(el.lang).toBe("de");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("follows a person who chose Sie", async () => {
    await openGerman(
      {
        route: "/invitations",
        session: { role: "owner" },
        api: { "GET /api/v1/household/invitations": { items: [] } },
      },
      "de-x-formal",
    );
    expect(
      await screen.findByText(
        "Laden Sie jemanden mit einem Link in diesen Haushalt ein.",
      ),
    ).toBeTruthy();
  });

  it("names an app that is off, and deletes its data by that name", async () => {
    const user = userEvent.setup();
    await openGerman({
      route: "/apps",
      session: { role: "owner" },
      api: {
        "GET /api/v1/household/modules": {
          items: [
            module("tasks", "Tasks", { de: "Aufgaben" }),
            module("radio", "Radio"),
          ],
        },
      },
    });
    expect(
      await screen.findByRole("switch", { name: "Aufgaben" }),
    ).toBeTruthy();
    // An app without a German name keeps the one it has.
    expect(screen.getByRole("switch", { name: "Radio" })).toBeTruthy();

    await user.click(
      screen.getByRole("button", { name: "Daten von Aufgaben löschen" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    await user.type(
      dialog.getByRole("textbox", { name: "Gib zur Bestätigung Aufgaben ein" }),
      "Aufgaben",
    );
    expect(
      dialog.getByRole<HTMLButtonElement>("button", { name: "Daten löschen" })
        .disabled,
    ).toBe(false);
  });

  it("shows a refusal of the server in German", async () => {
    await openGerman({
      route: "/members",
      api: {
        "GET /api/v1/household/members": problem(
          429,
          "urn:stube:problem:rate-limited",
          "Too many requests",
        ),
      },
    });
    expect(await screen.findByText(/Warte einen Moment/)).toBeTruthy();
  });

  it("shows_a_refusal_of_the_generated_client_in_german_once", async () => {
    const user = userEvent.setup();
    await openGerman({
      route: "/storage",
      api: {
        ...storage,
        "GET /api/v1/me": { instance_admin: true },
        "GET /api/v1/system/backup": { backup: null, alert: null },
        "GET /api/v1/admin/households": { items: [], next_cursor: null },
        "GET /api/v1/admin/files/mounts": { items: [] },
        "GET /api/v1/admin/files/mount-roots": {
          items: [{ id: "disk", path: "/srv/example/disk" }],
        },
        "GET /api/v1/admin/files/mount-roots/disk/folders?path=": problem(
          503,
          "urn:stube:problem:files:mount-unavailable",
          "The folder is not available",
        ),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Ordner anzeigen" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Ordner hinzufügen…" }),
    );

    const dialog = screen.getByRole("dialog", { name: "Ordner hinzufügen" });
    const said = await within(dialog).findByRole("alert");
    expect(said.textContent).toBe(
      "Das ging nicht: „The folder is not available“",
    );
  });
});

describe("the texts of Admin with Sie", () => {
  it("says_what_to_do_when_the_last_owner_would_be_demoted", async () => {
    const user = userEvent.setup();
    await openGerman({
      route: "/members",
      api: {
        "GET /api/v1/household": { id: "h", name: "Zuhause" },
        "GET /api/v1/household/members": members,
        [`PATCH /api/v1/household/members/${ADA}`]: problem(
          409,
          "urn:stube:problem:conflict",
          "Conflict",
          { household_id: "stube:core:household:x" },
        ),
      },
    });
    await user.click(
      await screen.findByRole("combobox", { name: /Ada Lovelace/ }),
    );
    await user.click(screen.getByRole("option", { name: "Gast" }));

    expect((await screen.findByRole("alert")).textContent.trim()).toBe(
      "Jeder Haushalt braucht eine Haushaltsleitung. Gib sie zuerst auch jemand anderem und versuche es dann noch einmal.",
    );
  });

  it("never say du", async () => {
    await loadAdminTexts("de-x-formal");
    expect(sayingDu(adminTexts())).toBeNull();
  });
});
