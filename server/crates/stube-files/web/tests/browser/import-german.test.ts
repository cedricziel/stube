import { render } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { Formats } from "../../src/format.ts";
import NextcloudPreview from "../../src/NextcloudPreview.svelte";
import { texts } from "../../src/texts/de-formal.ts";
import { axeViolations } from "../../test/axe.ts";
import { HOME, filesContext } from "../../test/fixtures.ts";
import WithTexts from "../../test/WithTexts.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
});

it("previews_and_copies_a_folder_in_german", async () => {
  await page.viewport(320, 640);
  const parent = await navigator.storage.getDirectory();
  const root = await parent.getDirectoryHandle(crypto.randomUUID(), {
    create: true,
  });
  await root.getFileHandle("Brief.txt", { create: true });
  await root.getFileHandle(".csync_journal.db", { create: true });
  const pick = vi
    .fn()
    .mockRejectedValueOnce(new DOMException("Blocked", "NotAllowedError"))
    .mockResolvedValue(root);
  vi.stubGlobal("showDirectoryPicker", pick);
  const ui = render(WithTexts, {
    texts,
    shows: NextcloudPreview as never,
    given: {
      ctx: filesContext({
        session: { accountId: "account", locale: "de-x-formal" },
        api: {
          "GET /api/v1/me/session": {
            account_id: "another",
            household_id: "family",
          },
        },
      }),
      home: HOME,
      formats: new Formats("de", "UTC"),
      onclose: () => undefined,
    },
  });
  const press = (name: string) => {
    ui.getByRole("button", { name }).click();
  };
  try {
    const dialog = await ui.findByRole("dialog", {
      name: "Vorschau für Nextcloud-Ordner",
    });
    const fits = async () => {
      expect(await axeViolations(dialog)).toEqual([]);
      expect(dialog.scrollWidth).toBe(dialog.clientWidth);
    };
    ui.getByText(/^Wählen Sie einen Ordner, den Nextcloud/);
    ui.getByRole("button", { name: "ZIP wählen" });
    press("Ordner wählen");
    await ui.findByText(/^Dieser Ordner konnte nicht gelesen werden\. Prüfen/);
    await fits();
    press("Ordner wählen");
    await ui.findByText("1 Datei · 1 Ordner · 0 Byte");
    ui.getByText("Ausgelassen (1)");
    ui.getByText(".csync_journal.db: Datei des Nextcloud-Programms");
    ui.getByText(/^Kopiert wird nach „Eigene Dateien“/);
    const name = ui.getByRole("textbox", {
      name: "Neuer Ordner in „Eigene Dateien“",
    });
    expect((name as HTMLInputElement).value).toBe(`${root.name} Probekopie`);
    await fits();
    press("In „Eigene Dateien“ kopieren");
    await ui.findByText(
      "Das Kopieren wurde angehalten. Melden Sie sich wieder mit dem ursprünglichen Konto und Haushalt an.",
    );
    ui.getByText("0 von 2 geprüft · 1 ausgelassen");
    ui.getByText(/^Beim Schließen bleiben .* denselben Ordner und dasselbe/);
    ui.getByText("Fortschritt im Einzelnen").click();
    ui.getByText("Brief.txt: steht noch aus");
    ui.getByRole("button", { name: "Noch einmal versuchen" });
    await fits();
  } finally {
    ui.unmount();
    await parent.removeEntry(root.name, { recursive: true });
  }
});
