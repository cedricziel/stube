import {
  BlobReader,
  BlobWriter,
  ZipWriter,
} from "@zip.js/zip.js/index-native.js";
import { createTestContext } from "@stube/sdk/testing";
import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { mount } from "../../src/index.ts";
import { libraryImport } from "../../src/library-imports.ts";
import { json, libraryServer } from "../library-server.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const mounted: (() => void)[] = [];
afterEach(async () => {
  libraryImport.reset();
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

async function zip(
  name: string,
  entries: Readonly<Record<string, string>>,
): Promise<File> {
  const writer = new ZipWriter(new BlobWriter(), {
    useWebWorkers: false,
    level: 0,
  });
  for (const [path, text] of Object.entries(entries))
    await writer.add(path, new BlobReader(new Blob([text])));
  return new File([await writer.close()], name);
}

it.each([390, 1200])(
  "zip_parts_from_choice_to_receipt_by_keyboard (%i)",
  async (width) => {
    await page.viewport(width, 844);
    const server = libraryServer();
    server.state.on = (call) =>
      call.route === "GET /api/photos/v1/timeline/buckets"
        ? Response.json({ buckets: [] })
        : call.route.includes("phone-backups")
          ? Response.json({ items: [] })
          : null;
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
      route: width < 500 ? "/albums" : "/",
    });
    ctx.api.fetch = (path, init) => server.api.fetch(path, init);
    const handle = mount(element, ctx);
    mounted.push(() => void handle.unmount());

    const entry = page.getByRole("button", {
      name: "Import an exported library",
    });
    await expect.element(entry).toBeVisible();
    (entry.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(page.getByRole("button", { name: "Choose ZIP files" }))
      .toBeVisible();
    const input = document.querySelector<HTMLInputElement>(
      'input[aria-label="Export ZIP files"]',
    );
    if (!input) throw new Error("no ZIP input");
    await userEvent.upload(input, [
      await zip("part-1.zip", {
        "Export/Holiday/a.jpg": "A".repeat(3_400_000),
        "Export/Archive/kept.jpg": "K",
        "Export/Trash/gone.jpg": "T",
        "Export/Holiday/metadata.json": JSON.stringify({ title: "Holiday" }),
        "Export/Holiday/a_very_long_name_without_any_break_that_must_wrap_in_the_dialog.jpg":
          "B",
      }),
      await zip("part-2.zip", {
        "Export/Holiday/a.jpg.json": json(),
        "Export/Archive/kept.jpg.json": json({ archived: true }),
        "../escape.jpg": "C",
      }),
    ]);
    const confirm = page.getByRole("button", { name: /^Import 3 items/ });
    await expect.element(confirm).toBeVisible();
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      document.documentElement.clientWidth,
    );
    for (const button of document.querySelectorAll("dialog[open] button"))
      expect(button.getBoundingClientRect().right).toBeLessThanOrEqual(
        window.innerWidth + 0.5,
      );
    // The guide shows this one: `docs/photos-import-library.md`.
    const path = `../../../../../../.vitest/library-preview-${String(width)}.png`;
    await page.getByRole("dialog").screenshot({ path });
    (confirm.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(page.getByText(/accounts for all 8 files/))
      .toBeVisible();
    expect(server.files()["Imported library/Holiday/a.jpg.xmp"]).toContain(
      "At the lake",
    );
    expect(server.albums[0]?.items.size).toBe(2);
    expect(Object.keys(server.files()).join()).not.toContain("escape");
  },
);
