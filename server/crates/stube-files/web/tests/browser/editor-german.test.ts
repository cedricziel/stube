import { screen, within } from "@testing-library/dom";
import { render } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { deviceDraft } from "../../src/device-draft.ts";
import NoteEditor from "../../src/NoteEditor.svelte";
import { texts } from "../../src/texts/de-formal.ts";
import { filesContext, folderId } from "../../test/fixtures.ts";
import WithTexts from "../../test/WithTexts.svelte";

const FOLDER = folderId(41);
const PHRASE = "synthetic unique passphrase";
afterEach(async () => {
  const ctx = filesContext();
  const left = await deviceDraft(ctx, FOLDER, ctx.signal);
  if (left.saved) await left.remove();
});

/** The dialog of a new note, or without a name the one that opens a locked copy. */
async function open(created?: string) {
  const given = {
    open: true,
    ctx: filesContext(),
    created,
    parent: FOLDER,
    label: "Verträge",
    uploadSource: Symbol("window"),
    discard: () => undefined,
  };
  const { unmount } = render(WithTexts, {
    texts,
    shows: NoteEditor,
    given,
  } as never);
  const dialog = within(await screen.findByRole("dialog"));
  const press = async (name: string) =>
    userEvent.click(await dialog.findByRole("button", { name }));
  return { dialog, press, unmount };
}

it("locks_and_unlocks_a_copy_on_this_device_in_german", async () => {
  await page.viewport(320, 640);
  const first = await open("Reise.md");
  await first.press("Auf diesem Gerät behalten");
  const phrase = first.dialog.getByLabelText("Passphrase für den Entwurf");
  await userEvent.fill(phrase, PHRASE);
  await first.press("Entwurf sperren");
  await first.dialog.findByText(
    "Die gesperrte Kopie ist auf diesem Gerät gespeichert.",
    {},
    { timeout: 20_000 },
  );
  first.unmount();

  const { dialog, press } = await open();
  await userEvent.fill(
    await dialog.findByLabelText("Passphrase für den Entwurf"),
    "wrong",
  );
  await press("Entwurf entsperren");
  await dialog.findByText(
    "Der Entwurf konnte nicht entsperrt werden. Prüfen Sie die Passphrase und den Ordner.",
    {},
    { timeout: 20_000 },
  );
  await press("Gesperrte Kopie entfernen");
  dialog.getByText(
    "Die gesperrte Kopie für diesen Ordner von diesem Gerät entfernen?",
  );
  await press("Kopie entfernen");
  await dialog.findByText("Die gesperrte Kopie wurde entfernt.");
  expect(dialog.queryByRole("alert")).toBeNull();
}, 60_000);
