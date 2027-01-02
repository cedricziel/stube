import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { beforeAll, describe, expect, it } from "vitest";
import { linkTexts } from "../src/link-texts.ts";
import PhotoLink from "../src/PhotoLink.svelte";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { PHOTOS_TEXTS } from "../src/texts/index.ts";
import { asset, json, open } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const link = {
  id: "stube:core:link:00000000-0000-7000-8000-000000000001",
  object: {
    id: asset(1),
    type: "photos/asset",
    title: "IMG 1",
    icon: "asset",
    deep_link: "/x",
  },
  role: "viewer",
  has_password: true,
  created_at: "2026-12-01T10:00:00Z",
  expires_at: "2026-12-08T10:00:00Z",
};

function dialog(state: string, texts = de, may = true): void {
  const base = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  const ctx = {
    ...base,
    api: {
      ...base.api,
      fetch: () => Promise.resolve(json({ state, allowed: may })),
    },
  };
  render(PhotoLink, {
    props: { open: true, ctx, id: asset(1), motion: false },
    context: new Map([[PHOTOS_TEXTS, texts]]),
  });
}

describe("Links in German", () => {
  it("lists_the_shared_links_and_ends_one", async () => {
    open("/albums", {
      texts: de,
      other: (url, init) => {
        if (url.pathname === "/api/v1/share-links")
          return json({ items: [link], next_cursor: null });
        if (init?.method === "DELETE")
          return new Response(null, { status: 204 });
        return undefined;
      },
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Geteilte Links" }),
    );
    const list = await screen.findByRole("list", { name: "Geteilte Links" });
    expect(list.textContent).toMatch(/Gültig bis .* · Passwort/);
    await fireEvent.click(
      within(list).getByRole("button", { name: "Link beenden: IMG 1" }),
    );

    expect(await screen.findByText("Link beendet")).toBeTruthy();
    expect(screen.getByText("Keine geteilten Links")).toBeTruthy();
  });

  it("names_the_link_dialog_and_says_why_there_is_no_link_yet", async () => {
    dialog("pending");

    const shown = within(screen.getByRole("dialog", { name: "Link teilen" }));
    expect(shown.getByRole("button", { name: "Schließen" })).toBeTruthy();
    expect(
      await shown.findByText(
        "Ein Link kann erstellt werden, sobald die Vorschau dieses Fotos fertig ist.",
      ),
    ).toBeTruthy();
  });

  it("speaks_formally_when_asked_to", async () => {
    dialog("unknown", deFormal);

    expect(await screen.findByText(/Schließen Sie diesen Dialog/)).toBeTruthy();
  });

  it.each([
    ["Du darfst", de],
    ["Sie dürfen", deFormal],
  ])("says_%s_when_a_photo_may_not_be_shared", async (who, texts) => {
    dialog("ready", texts, false);

    expect(
      await screen.findByText(`${who} dieses Foto nicht per Link teilen.`),
    ).toBeTruthy();
  });

  it("tries_again_on_the_shared_page_in_the_words_used_everywhere", () => {
    expect(linkTexts("de").again).toBe("Noch einmal versuchen");
  });
});
