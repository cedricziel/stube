import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { loadUiTexts } from "@stube/ui";
import TextsHarness from "../../../packages/ui/test/TextsHarness.svelte";
import App from "../../src/App.svelte";
import { inLanguage } from "../../src/boot/names.ts";
import type { Manifest } from "../../src/boot/types.ts";
import { loadTexts } from "../../src/texts/index.ts";
import "@stube/tokens/tokens.css";
import { filesFixture, manifestFixture, shellFixture } from "../fixtures.ts";

const files = filesFixture();
const manifest: Manifest = {
  ...manifestFixture,
  modules: [
    {
      ...files,
      surface: {
        ...files.surface,
        nav: { name: "Files", icon: "files", names: { de: "Dateien" } },
      },
    },
    { ...files, id: "other" },
  ],
};

let view: ReturnType<typeof mount> | undefined;
beforeEach(() => page.viewport(1280, 800));
afterEach(async () => {
  if (view) await unmount(view);
  view = undefined;
  await loadTexts("en");
  document.body.replaceChildren();
});

async function show(locale: string) {
  await loadTexts(locale);
  const booted = inLanguage(manifest, locale);
  const { shell } = shellFixture(
    () => Promise.resolve(Response.json({ items: [], unread_count: 0 })),
    { manifest: booted },
  );
  view = mount(App, {
    target: document.body,
    props: {
      booted: {
        manifest: booted,
        session: {
          account_id: "a",
          household_id: "h",
          display_name: "Ada",
          language: locale,
          role: "owner",
          scopes: [],
          csrf_token: "c",
          admin: null,
          idle_expires_at: "2027-01-01T00:00:00Z",
        },
      },
      shell,
      desktop: await shell.loadDesktop(),
      uiTexts: await loadUiTexts(locale),
      apple: false,
      loaderOptions: {
        contract: "1.0.0",
        svelte: "5",
        manifestSvelte: "5",
        importModule: () =>
          Promise.resolve({
            mount: (target: HTMLElement) => {
              const app = mount(TextsHarness, { target });
              return { unmount: () => unmount(app) };
            },
          }),
        sharedStyles: () => [],
      },
    },
  });
  flushSync();
  return shell;
}

describe("the desktop in German", () => {
  it("opens_the_launcher_in_german", async () => {
    await show("de");

    await page.getByRole("button", { name: "Startmenü", exact: true }).click();
    await expect
      .element(
        page.getByRole("combobox", {
          name: "Apps und Inhalte des Haushalts durchsuchen",
        }),
      )
      .toBeVisible();
    await userEvent.keyboard("einst");
    expect(
      [...document.querySelectorAll("[role=option]")].map((o) =>
        o.textContent.trim(),
      ),
    ).toContain("Einstellungen");
  });

  it("shows_the_translated_name_of_a_module", async () => {
    const shell = await show("de-AT");
    const [module] = inLanguage(manifest, "de-AT").modules;

    await expect
      .element(page.getByRole("button", { name: /^Dateien/ }).first())
      .toBeVisible();
    if (module) shell.windows.open(module);
    flushSync();
    await expect
      .element(
        page
          .getByRole("dialog", { name: "Dateien" })
          .or(page.getByRole("region", { name: "Dateien" }))
          .first(),
      )
      .toBeVisible();
  });

  it("fits_the_shortcuts_on_a_phone", async () => {
    await page.viewport(390, 844);
    await show("de");
    await userEvent.keyboard("{Control>}/{/Control}");

    const table = page.getByRole("table");
    await expect.element(table).toBeVisible();
    const { right } = table.element().getBoundingClientRect();
    // Inside the margin of the dialog, not only inside its edge.
    expect(right).toBeLessThanOrEqual(
      page.getByRole("dialog").element().getBoundingClientRect().right - 16,
    );
    await expect
      .element(page.getByText("Strg+K", { exact: true }))
      .toBeVisible();
  });

  it("leaves_an_app_that_is_not_translated_in_english", async () => {
    const shell = await show("de");
    const [module] = manifest.modules;
    if (module) shell.windows.open(module);
    flushSync();

    await expect.element(page.getByText("Upload failed")).toBeVisible();
    // The app is in a shadow root, which takes the language of the element around it.
    const app = page.getByText("Upload failed").element().getRootNode();
    expect((app as ShadowRoot).host.closest("[lang]")?.localName).toBe("div");
  });
});
