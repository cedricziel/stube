import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { largeText } from "../../../../../../web/packages/ui/test/large-text.ts";
import { pathId } from "../../src/api.ts";
import {
  SPACES,
  fileId,
  filesContext,
  node,
  nodePath,
} from "../../test/fixtures.ts";
import { mount } from "../../test/mount.ts";
// Loaded here, not while a test waits for it.
import "../../src/LetterView.svelte";
import "../../src/document-text.ts";

const BUDGET = node(fileId(81), "Budget.xlsx", {
  media_type:
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
});

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  document.documentElement.removeAttribute("style");
  await page.viewport(1280, 800);
});

/** The first sheet of a workbook in the viewer, in a browser whose font is `scale` times as large. */
async function open(rows: string[][], scale: number) {
  await page.viewport(1280, 800);
  document.body.style.margin = "0";
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  const el = document.createElement("div");
  el.style.height = "100vh";
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${BUDGET.id}`,
    api: {
      ...SPACES,
      [nodePath(BUDGET.id)]: BUDGET,
      [`GET /api/files/v1/files/${pathId(BUDGET.id)}/text`]: () =>
        Response.json({
          blocks: [
            { kind: "heading", level: 1, text: "Household" },
            { kind: "table", rows },
          ],
          truncated: false,
        }),
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return waitFor(() => {
    const table = el.querySelector("table");
    if (!table) throw new Error("No sheet");
    return table;
  });
}

it.each([1, 2])(
  "a_small_sheet_shows_its_columns_and_is_as_wide_as_them_at_text_times_%s",
  async (scale) => {
    const table = await open(
      [
        ["Item", "Cost", "Paid"],
        ["Rent", "950", "yes"],
        ["Power", "80", "no"],
      ],
      scale,
    );
    const cells = [
      ...table.querySelectorAll<HTMLElement>(
        "thead th, tbody tr:first-child td",
      ),
    ];
    expect(cells.map((cell) => cell.textContent.trim())).toEqual([
      "Item",
      "Cost",
      "Paid",
      "Rent",
      "950",
      "yes",
    ]);
    for (const cell of cells) {
      expect(cell.checkVisibility(), cell.textContent).toBe(true);
      // Its words on one line.
      expect(cell.scrollWidth).toBeLessThanOrEqual(cell.clientWidth);
    }
    const width = table.getBoundingClientRect().width;
    expect(width).toBeGreaterThan(120 * scale);
    expect(width).toBeLessThan(300 * scale);
    expect(document.documentElement.scrollWidth).toBe(1280);
  },
);

it("a_sheet_with_many_columns_scrolls_in_its_own_frame", async () => {
  const columns = Array.from({ length: 40 }, (_, n) => `Month ${String(n)}`);
  const table = await open([columns, columns.map(() => "1,234.50")], 2);
  const last = table.querySelector("thead th:last-child");
  expect(last?.checkVisibility()).toBe(true);
  const frame = table.parentElement;
  if (!frame) throw new Error("No frame");
  expect(frame.scrollWidth).toBeGreaterThan(frame.clientWidth);
  expect(frame.getBoundingClientRect().right).toBeLessThanOrEqual(1280);
  expect(document.documentElement.scrollWidth).toBe(1280);
});
