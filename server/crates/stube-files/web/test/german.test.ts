import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, screen, within } from "@testing-library/dom";
import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { note as du } from "../src/texts/note-de.ts";
import { note as formal } from "../src/texts/note-de-formal.ts";
import { versions as duVersions } from "../src/texts/versions-de.ts";
import { versions as formalVersions } from "../src/texts/versions-de-formal.ts";
import { saveCopy } from "../src/note-save.ts";
import { axeViolations } from "./axe.ts";
import { fileId, problem } from "./fixtures.ts";
import { BOOK, filled } from "./notes-server.ts";
import TextsWindow from "./TextsWindow.svelte";

const GARDEN = fileId(11);

it("a_note_and_its_versions_speak_the_language_of_their_window", async () => {
  const server = filled();
  const garden = server.files.get(GARDEN);
  if (!garden) throw new Error("no garden");
  garden.version = 2;
  server.earlier.set(GARDEN, [{ text: "Beans", version: 1 }]);
  const ctx = {
    ...createTestContext({ module: { id: "notes", version: "0.1.0" } }),
    api: server.api,
  };
  const { container } = render(TextsWindow, {
    texts: { note: formal, versions: formalVersions },
    ctx,
    note: { ...garden, id: GARDEN, name: "Garden.md" } as never,
    source: "- [x] Milk\n- [ ] Eggs",
  });
  screen.getByRole("img", { name: "Erledigt" });
  const list = await screen.findByRole("list", { name: "Versionen" });
  fireEvent.click(
    within(list).getByRole("button", { name: /^Ansehen: Gespeichert: / }),
  );
  await screen.findByRole("region", { name: "Text dieser Version" });
  screen.getByRole("button", { name: "Wiederherstellen" });
  expect(container.ownerDocument.body.textContent).toContain(
    "Alle Versionen bleiben erhalten und brauchen Speicherplatz.",
  );
  expect(await axeViolations(container)).toEqual([]);
});

it("a_refused_save_is_told_in_the_language_of_the_window", async () => {
  const api = {
    fetch: () =>
      Promise.resolve(problem(403, "urn:stube:problem:insufficient-scope")),
  } as unknown as Parameters<typeof saveCopy>[0];
  const draft = { parent: BOOK, name: "Garten.md", text: "Bohnen" };
  const told = async (texts: typeof du) =>
    (await saveCopy(api, draft, texts)).message;
  expect(await told(du)).toContain("Dein Text ist noch hier.");
  expect(await told(formal)).toContain("Ihr Text ist noch hier.");
});

it("the_formal_texts_never_say_du", () => {
  /** Said only with these values. */
  const long = ({ save, rename, ticks }: typeof du) => [
    save.copied("x", true, true),
    save.changedCopied("x", "y", true),
    save.saved("x", true),
    rename.will(1, true),
    ticks.back("x", 1),
    ticks.gone("x", 1),
  ];
  expect(sayingDu([du, long(du), duVersions])).not.toBeNull();
  expect(sayingDu([formal, long(formal), formalVersions])).toBeNull();
});
