import type { MountHandle } from "@stube/sdk";
import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { loadTexts, texts } from "../../src/texts/index.ts";
import { axeViolations } from "../axe.ts";
import { sayingDu } from "../../../packages/ui/test/german.ts";
import { json, openSettings, problem } from "./fixtures.ts";

let handle: MountHandle | undefined;
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  await loadTexts("en");
});

type Options = NonNullable<Parameters<typeof openSettings>[0]>;

async function openGerman(options: Options, locale = "de") {
  const opened = openSettings({ ...options, session: { locale } });
  handle = await opened.handle;
  return opened;
}

const refuseSave = (type: string, title: string, detail: string) => ({
  "PATCH /api/v1/me": problem(409, type, title, { detail }),
});

describe("Settings in German", () => {
  it("opens in German and says so", async () => {
    const { el } = await openGerman({ route: "/profile" });

    expect(await screen.findByRole("heading", { name: "Profil" })).toBeTruthy();
    expect(
      screen.getByRole("navigation", { name: "Einstellungen" }),
    ).toBeTruthy();
    expect(el.lang).toBe("de");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("follows a person who chose Sie", async () => {
    await openGerman({ route: "/profile" }, "de-x-formal");
    expect(await screen.findByText("So sieht Sie Ihr Haushalt.")).toBeTruthy();
  });

  it.each([
    [
      "urn:stube:problem:rate-limited",
      /^Warte einen Moment und versuche es dann noch einmal\.$/,
    ],
    [
      "urn:stube:problem:conflict",
      /^Der Server meldet: „The account is locked\.“$/,
    ],
  ])(
    "shows a known and an unknown problem in German: %s",
    async (type, said) => {
      const user = userEvent.setup();
      await openGerman({
        route: "/language",
        api: refuseSave(type, "Refused", "The account is locked."),
      });
      await user.click(await screen.findByRole("radio", { name: /^English/ }));
      await user.click(screen.getByRole("button", { name: "Speichern" }));

      expect((await screen.findByRole("alert")).textContent.trim()).toMatch(
        said,
      );
    },
  );

  it("names the apps as the desktop does", async () => {
    const appNames = { calendar: "Kalender", contacts: "Kontakte" };
    await openGerman({
      route: "/app-passwords?connect=calendar",
      appNames,
      api: {
        "GET /api/v1/me/app-passwords": { items: [], next_cursor: null },
        "GET /.well-known/stube": json({
          public_url: "https://stube.example",
          modules: [{ id: "calendar", protocols: ["caldav"] }],
        }),
      },
    });
    expect(
      await screen.findByRole("heading", {
        name: "Handy mit „Kalender“ verbinden",
      }),
    ).toBeTruthy();
  });

  it("names the roles in a household", async () => {
    const user = userEvent.setup();
    await openGerman({
      route: "/households",
      session: { locale: "de", accountId: "a" },
      api: {
        "GET /api/v1/me/households": json({
          items: [{ id: "h", name: "Zuhause", role: "owner", current: true }],
        }),
        "GET /api/v1/household/members": json({
          items: [
            { id: "b", username: "bo", display_name: "Bo", role: "guest" },
          ],
        }),
      },
    });
    expect(await screen.findByText("Haushaltsleitung")).toBeTruthy();
    await user.click(
      screen.getByRole("button", { name: "Mitglieder von Zuhause" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(await dialog.findByText("Gast")).toBeTruthy();
  });
});

describe("the check after a phone is connected", () => {
  it.each(["de", "de-x-formal"])(
    "names the books as Contacts shows them (%s)",
    async (tag) => {
      await loadTexts(tag);
      expect(texts().phone.check).toContain("in „Privat“ oder in „Haushalt“");
    },
  );
});

describe("the texts with Sie", () => {
  it("never say du", async () => {
    await loadTexts("de-x-formal");
    expect(sayingDu(texts())).toBeNull();
  });
});
