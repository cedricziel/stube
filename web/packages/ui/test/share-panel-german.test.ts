import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "svelte";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { loadUiTexts, type SharePanel } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import ShareGermanHarness from "./ShareGermanHarness.svelte";

beforeAll(async () => {
  await import("../src/SharePanelBody.svelte");
}, 60_000);
afterEach(cleanup);

const OBJECT = "stube:tasks:list:0190aa00-0000-7000-8000-000000000051";
const GRACE = "stube:core:account:0190aa00-0000-7000-8000-000000000009";
const HEIDI = "stube:core:account:0190aa00-0000-7000-8000-00000000000a";
const GUEST = "stube:core:account:0190aa00-0000-7000-8000-00000000000b";
const object = encodeURIComponent(OBJECT);
const about = { type: "x", title: "Einkauf", icon: "list", id: OBJECT };

const share = (
  id: number,
  subject: string,
  role: string,
  audience?: string,
) => ({
  id: `stube:core:share:0190aa00-0000-7000-8000-00000000007${String(id)}`,
  object: about,
  subject,
  role,
  ...(audience ? { audience } : {}),
  etag: '"1"',
  expires_at: null,
  created_at: "2026-12-01T10:00:00Z",
  created_by: GRACE,
});

type Panel = Omit<
  ComponentProps<typeof SharePanel>,
  "ctx" | "object" | "formats"
>;

/** Opens the panel in German. `shares` and `links` are what the server lists. */
async function open(
  panel: Panel,
  { shares = [], links = [] }: { shares?: unknown[]; links?: unknown[] } = {},
) {
  const ctx = createTestContext({
    api: {
      "POST /api/v1/authz/check": { allowed: true },
      [`GET /api/v1/shares?object=${object}&limit=200`]: { items: shares },
      [`GET /api/v1/share-links?object=${object}&limit=200`]: { items: links },
      "GET /api/v1/household/members": {
        items: [
          { id: GRACE, display_name: "Grace", role: "member" },
          { id: HEIDI, display_name: "Heidi", role: "member" },
          { id: GUEST, display_name: "Gustav", role: "guest" },
        ],
      },
      "POST /api/v1/share-links": {
        id: "stube:core:link:0190aa00-0000-7000-8000-000000000081",
        url: "https://stube.example/s/#secret",
      },
    },
  });
  render(ShareGermanHarness, {
    texts: await loadUiTexts("de"),
    panel: {
      ctx,
      object: OBJECT,
      formats: { date: () => "8. Dezember" },
      ...panel,
    },
  });
  await screen.findByRole("region", { name: "Teilen" });
  return ctx;
}

/** English words that a text of the panel could have left behind. */
const english =
  /\b(the|share|sharing|access|link expires|everyone|household|guest|people|only|copy|cancel|remove|password)\b/i;
const said = () => {
  const names = [...document.querySelectorAll("[aria-label]")].map((node) =>
    node.getAttribute("aria-label"),
  );
  return [document.body.textContent, ...names].join(" | ");
};

const collection = {
  name: "Einkauf",
  kind: "Liste",
  one: "Aufgabe",
  many: "Aufgaben",
  count: 3,
  locale: "de-DE",
};
const list: Panel = {
  roles: { viewer: "Ansehen", editor: "Ändern" },
  links: false,
  everyone: true,
  changeRoles: true,
  collection,
};

describe("the sharing panel in German", () => {
  it("shares_a_list_with_a_person", async () => {
    const user = userEvent.setup();
    await open(list);

    expect(
      await screen.findByText("Mit niemandem im Haushalt geteilt"),
    ).toBeTruthy();
    await user.click(
      await screen.findByRole("combobox", { name: "Teilen mit" }),
    );
    await user.click(screen.getByRole("option", { name: "Heidi" }));
    expect(screen.getByRole("combobox", { name: "Zugriff" })).toBeTruthy();
    expect(said()).not.toMatch(english);
    await user.click(screen.getByRole("button", { name: "Teilen" }));

    expect(
      screen.getByText("Heidi sieht dann alle 3 Aufgaben in „Einkauf“."),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Abbrechen" })).toBeTruthy();
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("stops_sharing_with_one_of_several", async () => {
    const user = userEvent.setup();
    const ctx = createTestContext();
    await open(list, {
      shares: [
        share(1, HEIDI, "viewer"),
        share(2, GUEST, "viewer"),
        share(3, ctx.session.householdId, "editor", "members"),
      ],
    });

    expect(
      await screen.findByText("Über „Alle im Haushalt“: Ändern"),
    ).toBeTruthy();
    expect(screen.getByText("Gast, sieht das jetzt nicht")).toBeTruthy();
    expect(
      screen.getByRole("combobox", { name: "Zugriff für alle im Haushalt" }),
    ).toBeTruthy();
    expect(said()).not.toMatch(english);
    await user.click(
      screen.getByRole("button", { name: "Zugriff für Heidi beenden" }),
    );

    expect(
      screen.getByText(
        "Nicht mehr mit Heidi teilen? Über „Alle im Haushalt“ bleibt „Einkauf“ sichtbar.",
      ),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Nicht mehr teilen" }),
    ).toBeTruthy();
  });

  it("makes_a_link_to_a_photo", async () => {
    const user = userEvent.setup();
    await open({ people: false, password: true });

    expect(await screen.findByLabelText("Passwort (optional)")).toBeTruthy();
    expect(screen.getByText("Mindestens 12 Zeichen")).toBeTruthy();
    expect(
      screen.getByRole("combobox", { name: "Gültigkeit" }).textContent,
    ).toContain("7 Tage");
    await user.click(screen.getByRole("button", { name: "Link erstellen" }));

    expect(
      await screen.findByRole("button", { name: "Link kopieren" }),
    ).toBeTruthy();
    expect(said()).not.toMatch(english);
  });

  it("ends_a_link_to_a_photo", async () => {
    const { session } = createTestContext();
    await open(
      { people: false, password: true },
      {
        links: [
          {
            id: "stube:core:link:0190aa00-0000-7000-8000-000000000082",
            role: "viewer",
            created_by: session.accountId,
            created_at: "2026-12-01T10:00:00Z",
            expires_at: "2026-12-08T10:00:00Z",
            has_password: true,
            object: about,
          },
        ],
      },
    );

    expect(
      await screen.findByText("Gültig bis 8. Dezember · Passwort"),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Link beenden" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Neuer Link" })).toBeTruthy();
    expect(said()).not.toMatch(english);
  });

  it("shares_an_album_or_a_file_without_a_question", async () => {
    await open({}, { shares: [share(1, HEIDI, "editor")] });

    expect(
      await screen.findByText("Bearbeiten", { selector: ".meta" }),
    ).toBeTruthy();
    expect(screen.getByRole("combobox", { name: "Person" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Link erstellen" })).toBeTruthy();
    expect(said()).not.toMatch(english);
  });
});
