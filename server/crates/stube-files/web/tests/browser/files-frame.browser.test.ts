import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { mount } from "../../test/mount.ts";
import { HOME, SPACES, fileId, filesContext, folder, folderId, node } from "../../test/fixtures.ts";

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "A folder whose name is far too long for any phone to show in one go");
const SCAN = node(fileId(9), "scan.pdf", { size: 4_800_000, media_type: "application/pdf" });

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

describe("The Files frame on a phone", () => {
  it.each([320, 390, 520])("fits_%i_px_with_the_date_and_size_under_the_name", async (width) => {
    await page.viewport(width, 844);
    const el = document.createElement("div");
    el.style.height = "600px";
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${HOME}`,
      api: { ...SPACES, ...folder(ROOT, [DOCS, SCAN]) },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    const row = await waitFor(() => {
      const found = el.querySelector<HTMLElement>(`[data-node="${SCAN.id}"]`);
      if (!found) throw new Error("no rows");
      return found;
    });

    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    expect(row.closest("[role=option]")?.getBoundingClientRect().height).toBe(48);
    expect(row.querySelector("[data-tile]")?.getBoundingClientRect().width).toBe(32);
    const under = row.querySelector<HTMLElement>(".under");
    expect(under?.getBoundingClientRect().height).toBeGreaterThan(0);
    // The narrow header names the active sort, and only that one.
    const header = (): string[] =>
      [...el.querySelectorAll<HTMLElement>(".header button")]
        .filter((button) => button.checkVisibility())
        .map((button) => button.textContent.trim());
    expect(header()).toEqual(["Name"]);
    const more = el.querySelector<HTMLElement>('button[aria-label="More"]');
    if (!more) throw new Error("no More");
    await userEvent.click(more);
    await userEvent.click(page.getByRole("menuitem", { name: "Sort by date modified" }));
    await waitFor(() => {
      expect(header()).toEqual(["Modified"]);
    });
    for (const label of ["Add", "More"]) {
      const button = el.querySelector(`button[aria-label="${label}"]`)?.getBoundingClientRect();
      expect(button?.width, label).toBeGreaterThan(0);
      expect(button?.right, label).toBeLessThanOrEqual(width);
    }
  });

  it("keeps_every_sort_of_a_link_in_its_menu", async () => {
    await page.viewport(390, 844);
    const el = document.createElement("div");
    el.style.height = "600px";
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: { kind: "open", objects: [{ id: DOCS.id, type: "files/folder" }] },
      api: folder(DOCS, [SCAN]),
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {
      if (!el.querySelector(`[data-node="${SCAN.id}"]`)) throw new Error("no rows");
    });

    const header = (): string[] =>
      [...el.querySelectorAll<HTMLElement>(".header button")]
        .filter((button) => button.checkVisibility())
        .map((button) => button.textContent.trim());
    expect(header()).toEqual(["Name"]);
    await userEvent.click(page.getByRole("button", { name: "More" }));
    await userEvent.click(page.getByRole("menuitem", { name: "Sort by size" }));
    await waitFor(() => {
      expect(header()).toEqual(["Size"]);
    });
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });
});
