import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import axe from "axe-core";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";
// Loaded here, not while a test waits for it.
import "../../src/LinkPages.svelte";
import "../../src/PlaceList.svelte";

const ROOT = node(HOME, "");
const DOCS = node(
  folderId(3),
  "A folder whose name is far too long for any phone to show in one go",
);
const SCAN = node(fileId(9), "scan.pdf", {
  size: 4_800_000,
  media_type: "application/pdf",
});

// A link's window loads its view when it first opens, which a busy runner does slowly.
const LINK_WINDOW = { timeout: 10_000 };
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  delete document.documentElement.dataset["theme"];
});

/** The words that are too faint to read on what is behind them. */
async function faintWords(el: HTMLElement): Promise<string[]> {
  const { passes, violations } = await axe.run(el, {
    runOnly: ["color-contrast"],
  });
  expect(passes.length).toBeGreaterThan(0);
  return violations.flatMap((rule) => rule.nodes.map((node) => node.html));
}

describe("The Files frame on a phone", () => {
  it.each([
    [320, "light"],
    [320, "dark"],
    [390, "light"],
    [390, "dark"],
    [520, "light"],
  ])(
    "fits_%i_px_with_the_date_and_size_under_the_name_in_the_%s_theme",
    async (width, theme) => {
      document.documentElement.dataset["theme"] = theme;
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
      expect(row.closest("[role=option]")?.getBoundingClientRect().height).toBe(
        48,
      );
      expect(
        row.querySelector("[data-tile]")?.getBoundingClientRect().width,
      ).toBe(32);
      const under = row.querySelector<HTMLElement>(".under");
      expect(under?.getBoundingClientRect().height).toBeGreaterThan(0);
      expect(await faintWords(el)).toEqual([]);
      // The narrow header names the active sort, and only that one.
      const header = (): string[] =>
        [...el.querySelectorAll<HTMLElement>(".header button")]
          .filter((button) => button.checkVisibility())
          .map((button) => button.textContent.trim());
      expect(header()).toEqual(["Name"]);
      const more = el.querySelector<HTMLElement>('button[aria-label="More"]');
      if (!more) throw new Error("no More");
      await userEvent.click(more);
      await userEvent.click(
        page.getByRole("menuitem", { name: "Sort by date modified" }),
      );
      await waitFor(() => {
        expect(header()).toEqual(["Modified"]);
      });
      for (const label of ["Add", "More"]) {
        const button = el
          .querySelector(`button[aria-label="${label}"]`)
          ?.getBoundingClientRect();
        expect(button?.width, label).toBeGreaterThan(0);
        expect(button?.right, label).toBeLessThanOrEqual(width);
      }
    },
  );

  async function open(
    width: number,
    fields: Parameters<typeof filesContext>[0],
  ): Promise<HTMLElement> {
    await page.viewport(width, 844);
    const el = document.createElement("div");
    el.style.height = "600px";
    document.body.append(el);
    const handle = mount(el, filesContext(fields));
    cleanup.push(() => handle.unmount());
    return el;
  }

  it.each([
    [
      "/mounts",
      "Mounts",
      {
        "GET /api/files/v1/mounts": { items: [] },
        "GET /api/files/v1/mounts/available": { items: [] },
      },
    ],
    [
      "/shared",
      "Shared with me",
      {
        "GET /api/v1/shares?subject=me&limit=200": {
          items: [],
          next_cursor: null,
        },
      },
    ],
  ])(
    "names_the_page_%s_where_the_sidebar_is_hidden",
    async (route, title, api) => {
      const el = await open(320, {
        route,
        session: { role: "admin" },
        api: { ...SPACES, ...api },
      });
      const name = await waitFor(() => {
        const found = el.querySelector<HTMLElement>(
          ".trail [aria-current=page]",
        );
        if (!found) throw new Error("no title");
        return found;
      });
      expect(name.textContent.trim()).toBe(title);
      expect(name.getBoundingClientRect().right).toBeLessThan(320);

      await page.viewport(1280, 844);
      await waitFor(() => {
        expect(el.querySelector(".trail [aria-current=page]")).toBeNull();
      });
    },
  );

  it.each([320, 1280])(
    "offers_nothing_to_add_in_a_folder_of_the_server_at_%i_px",
    async (width) => {
      const disk = node(folderId(7), "Disk", { origin: "external" });
      const el = await open(width, {
        route: `/folder/${disk.id}`,
        api: {
          ...SPACES,
          ...folder(disk, [], [ROOT]),
          "POST /api/v1/authz/check": { allowed: true },
        },
      });
      await waitFor(() => {
        expect(el.textContent).toContain("This folder is empty");
      });
      expect(el.textContent).not.toContain("Files you add here");
      for (const name of ["Add", "Upload", "New folder", "New note"])
        expect(
          page.getByRole("button", { name, exact: true }).elements(),
          name,
        ).toEqual([]);
      await expect
        .element(page.getByRole("button", { name: "More" }))
        .toBeVisible();
    },
  );

  it("keeps_every_sort_of_a_link_in_its_menu", async () => {
    await page.viewport(390, 844);
    const el = document.createElement("div");
    el.style.height = "600px";
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: DOCS.id, type: "files/folder" }],
      },
      api: folder(DOCS, [SCAN]),
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {
      if (!el.querySelector(`[data-node="${SCAN.id}"]`))
        throw new Error("no rows");
    }, LINK_WINDOW);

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
