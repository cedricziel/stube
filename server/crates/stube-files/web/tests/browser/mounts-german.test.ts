import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import MountBanner from "../../src/MountBanner.svelte";
import { texts } from "../../src/texts/de-formal.ts";
import {
  filesContext,
  folderId,
  mountItem,
  node,
} from "../../test/fixtures.ts";
import WithTexts from "../../test/WithTexts.svelte";

it("the_banner_of_a_server_folder_leaves_room_for_its_text_in_german", async () => {
  await page.viewport(320, 640);
  const folder = node(folderId(20), "Medien", { origin: "external" });
  const ui = render(WithTexts, {
    texts,
    shows: MountBanner as never,
    given: {
      ctx: filesContext({
        session: { role: "admin", locale: "de-x-formal" },
        api: {
          "GET /api/files/v1/mounts": {
            items: [
              mountItem({
                folder: folder.id,
                state: "unavailable",
                problem: "empty",
              }),
            ],
          },
        },
      }),
      trail: [folder],
      labelOf: () => folder.name,
    },
  });
  const check = await ui.findByRole("button", { name: "Noch einmal prüfen" });
  const text = ui.getByText(/^Der Ordner ist jetzt leer/);
  expect(check.getBoundingClientRect().top).toBeGreaterThanOrEqual(
    text.getBoundingClientRect().bottom,
  );
  await page.viewport(1280, 640);
  expect(check.getBoundingClientRect().top).toBeLessThan(
    text.getBoundingClientRect().bottom,
  );
  ui.unmount();
});
