import { render } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { pathId } from "../../src/api.ts";
import { blake3Hex } from "../../src/blake3.ts";
import FolderExport from "../../src/FolderExport.svelte";
import { texts } from "../../src/texts/de-formal.ts";
import { axeViolations } from "../../test/axe.ts";
import {
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";
import WithTexts from "../../test/WithTexts.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
});

it("exports_a_folder_in_german", async () => {
  await page.viewport(320, 640);
  vi.stubGlobal(
    "showDirectoryPicker",
    vi
      .fn()
      .mockRejectedValueOnce(new DOMException("Blocked", "NotAllowedError"))
      .mockResolvedValue(await navigator.storage.getDirectory()),
  );
  const data = new Blob(["Hallo"]);
  const trip = node(folderId(42), "Reise");
  const letter = node(fileId(5), "Brief.txt", {
    blake3: await blake3Hex(data),
  });
  const ui = render(WithTexts, {
    texts,
    shows: FolderExport as never,
    given: {
      ctx: filesContext({
        session: { locale: "de-x-formal" },
        api: {
          ...folder(trip, [letter, node(fileId(6), "Alt.txt")]),
          [`GET /api/files/v1/files/${pathId(letter.id)}/content`]: () =>
            new Response(data),
        },
      }),
      folder: trip.id,
      label: "Reise",
      space: null,
      onclose: () => undefined,
    },
  });
  const dialog = await ui.findByRole("dialog", {
    name: "„Reise“ exportieren",
  });
  ui.getByText(/^Wählen Sie einen privaten Ort/);
  const choose = () => {
    ui.getByRole("button", { name: "Ziel wählen" }).click();
  };
  choose();
  await ui.findByText(/^Der Export wurde nicht fertig\. Prüfen Sie/);
  choose();
  await ui.findByText("1 Datei geprüft", {}, { timeout: 10_000 });
  ui.getByText("Alt.txt: ohne Prüfsumme, nicht kopiert");
  ui.getByText(/^Es konnte nicht geprüft werden, ob sich während des Exports/);
  expect(await axeViolations(dialog)).toEqual([]);
  expect(dialog.scrollWidth).toBe(dialog.clientWidth);
  ui.unmount();
});
