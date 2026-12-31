import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import App from "../../src/App.svelte";
import { texts } from "../../src/texts/de-formal.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
} from "../../test/fixtures.ts";
import WithTexts from "../../test/WithTexts.svelte";

it("the_list_of_paperwork_fits_a_small_phone_in_german", async () => {
  await page.viewport(320, 640);
  // Fonts differ between computers: this leaves room for wider ones.
  document.body.style.letterSpacing = "0.05em";
  const letter = node(fileId(5), "Nebenkostenabrechnung_2026.pdf");
  const ctx = filesContext({
    session: { locale: "de-x-formal" },
    route: "/paperwork",
    api: { ...SPACES, ...folder(node(HOME, ""), []) },
  });
  const others = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = async (url, init) => {
    const { pathname, searchParams } = new URL(url, "http://stube.test");
    if (pathname === "/api/v1/search")
      return Response.json({
        items: searchParams.has("facets")
          ? []
          : [{ id: letter.id, type: "files/file", title: letter.name }],
        facets: [],
        facets_exact: true,
        next_cursor: null,
      });
    if (pathname === "/api/files/v1/nodes/stat")
      return Response.json({
        items: [
          {
            ...letter,
            parent: HOME,
            paperwork: {
              supplier: null,
              document_date: null,
              amount_minor: null,
              currency: null,
            },
          },
        ],
        not_found: [],
      });
    return others(url, init);
  };
  const ui = render(WithTexts, {
    texts,
    shows: App as never,
    given: { ctx },
  });
  // The list loads on first use, which can take over a second on a busy machine.
  await ui.findByRole(
    "button",
    { name: "Angaben zu „Nebenkostenabrechnung_2026.pdf“ ergänzen" },
    { timeout: 10_000 },
  );
  // A table that is too wide widens the list, and with it the search field.
  const list = ui.getByRole("group", { name: "Unterlagen" });
  expect(list.getBoundingClientRect().right).toBeLessThanOrEqual(320);
  // A name on two lines starts where a short one does, and nothing says what is not known.
  const name = ui.getByRole("button", { name: letter.name });
  const written = document.createRange();
  written.selectNodeContents(name);
  const lines = [...written.getClientRects()].map(({ left }) => left);
  expect(lines.length).toBeGreaterThan(1);
  expect(Math.max(...lines) - Math.min(...lines)).toBeLessThan(1);
  for (const label of ui.queryAllByText("Absender"))
    expect(label.checkVisibility()).toBe(false);
  document.body.style.letterSpacing = "";
  ui.unmount();
});
