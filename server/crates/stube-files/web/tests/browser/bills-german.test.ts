import { fireEvent, render, screen } from "@testing-library/svelte";
import {
  Encrypter,
  generateIdentity,
  identityToRecipient,
} from "age-encryption";
import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { pathId } from "../../src/api.ts";
import Bills from "../../src/Bills.svelte";
import { texts } from "../../src/texts/de-formal.ts";
import { axeViolations } from "../../test/axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";
import { Formats } from "../../src/format.ts";
import Requests from "../../src/Requests.svelte";
import WithTexts from "../../test/WithTexts.svelte";

afterEach(() => {
  document.body.replaceChildren();
});

it("finds_and_imports_a_private_bill_in_german", async () => {
  await page.viewport(320, 640);
  const identity = await generateIdentity();
  const encrypt = new Encrypter();
  encrypt.addRecipient(await identityToRecipient(identity));
  const text = await encrypt.encrypt("Supplier: Stadtwerke\n\nGrundpreis\n");
  const bill = node(folderId(2), "Bill-" + "a".repeat(32));
  render(WithTexts, {
    texts,
    shows: Bills as never,
    given: {
      ctx: filesContext({
        session: { locale: "de-x-formal" },
        api: {
          ...SPACES,
          ...folder(node(HOME, ""), [bill]),
          ...folder(bill, [
            node(fileId(1), "bill.txt.age"),
            node(fileId(2), "original.jpg.age"),
          ]),
          [`GET /api/files/v1/files/${pathId(fileId(1))}/content`]: () =>
            new Response(new Uint8Array(text)),
        },
      }),
      onclose: () => undefined,
    },
  });
  const dialog = await screen.findByRole("dialog", {
    name: "Private Rechnungen",
  });
  (await screen.findByRole("button", { name: "Schlüssel erstellen" })).click();
  await screen.findByRole("button", {
    name: "Neuen privaten Schlüssel herunterladen",
  });
  const key = screen.getByLabelText("Schlüssel für Rechnungen");
  // Both end at the same edge: a field that is too wide widens everything above the buttons.
  expect(key.getBoundingClientRect().right).toBeLessThanOrEqual(
    screen.getByRole("button", { name: "Schließen" }).getBoundingClientRect()
      .right,
  );
  await userEvent.upload(key, new File([identity], "bill.key"));
  await fireEvent.input(screen.getByLabelText("Wörter auf der Rechnung"), {
    target: { value: "Grundpreis" },
  });
  (
    await screen.findByRole("button", { name: "Auf diesem Gerät suchen" })
  ).click();
  await screen.findByRole("button", {
    name: "Original herunterladen: „Stadtwerke“",
  });
  expect(await axeViolations(dialog)).toEqual([]);
  expect(dialog.scrollWidth).toBe(dialog.clientWidth);

  (await screen.findByRole("button", { name: "Scan importieren" })).click();
  await userEvent.upload(
    await screen.findByLabelText("Foto der Rechnung"),
    new File(["photo"], "bill.png", { type: "image/png" }),
  );
  await fireEvent.input(screen.getByLabelText("Erkannter Text"), {
    target: { value: "Stadtwerke\nGrundpreis" },
  });
  (
    await screen.findByRole("button", { name: "Auf diesem Gerät prüfen" })
  ).click();
  const sender = await screen.findByLabelText<HTMLInputElement>("Absender");
  expect(sender.value).toBe("Stadtwerke");
  expect(dialog.scrollWidth).toBe(dialog.clientWidth);
  // It is no picture, so nothing is saved.
  (
    await screen.findByRole("button", {
      name: "Rechnung verschlüsselt speichern",
    })
  ).click();
  await screen.findByText(
    "Prüfen Sie das Bild, den Schlüssel und ob nur Sie „Eigene Dateien“ öffnen können.",
  );
});

it("keeps_the_button_of_a_file_request_on_one_line_in_german", async () => {
  await page.viewport(320, 640);
  render(WithTexts, {
    texts,
    shows: Requests as never,
    given: {
      ctx: filesContext({
        session: { locale: "de-x-formal" },
        api: {
          "GET /api/v1/share-links?mine=true&limit=200": {
            items: [
              {
                id: "lnk_0198c000-0000-7000-8000-000000000061",
                role: "uploader",
                object: {
                  id: folderId(3),
                  type: "files/folder",
                  title: "Belege",
                },
                expires_at: "2027-01-03T12:00:00Z",
              },
            ],
            next_cursor: null,
          },
        },
      }),
      folder: null,
      label: "",
      formats: new Formats("de", "UTC"),
      onclose: () => undefined,
    },
  });
  const words = document.createRange();
  words.selectNodeContents(await screen.findByText("Beenden"));
  expect(words.getClientRects()).toHaveLength(1);
});
