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
import lateFont from "../../../packages/tokens/fonts/atkinson-hyperlegible-next-latin.woff2?url";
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
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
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

  it.each([1, 1.5, 2])(
    "the_shortcuts_fit_a_small_phone_at_text_times_%s",
    async (scale) => {
      await page.viewport(320, 640);
      document.documentElement.style.fontSize = `${String(16 * scale)}px`;
      document.documentElement.style.setProperty("--text-scale", String(scale));
      await show("de");
      await userEvent.keyboard("{Control>}/{/Control}");
      await expect.element(page.getByRole("dialog")).toBeVisible();
      const dialog = page.getByRole("dialog").element();
      expect(dialog.scrollTop).toBe(0);
      expect(dialog.scrollWidth).toBe(dialog.clientWidth);
      const edge = dialog.getBoundingClientRect().right - 16;
      for (const cell of dialog.querySelectorAll("td, kbd"))
        expect(
          cell.getBoundingClientRect().right,
          cell.textContent,
        ).toBeLessThanOrEqual(edge);
    },
  );

  it.each([
    ["en", ["Home", "Search", "Apps", "Notifications", "Account"]],
    ["de", ["Start", "Suchen", "Apps", "Mitteilungen", "Konto"]],
  ])("names_every_control_of_the_phone_bar_in_%s", async (locale, captions) => {
    await page.viewport(360, 640);
    const shell = await show(locale);
    const [module] = manifest.modules;
    if (module) shell.windows.open(module);
    flushSync();
    const controls = () => [
      ...document.querySelectorAll<HTMLButtonElement>(
        ".bottom-bar button[aria-label]",
      ),
    ];
    const words = (b: HTMLButtonElement) => b.querySelector(".caption");
    expect(controls().map((b) => words(b)?.textContent)).toEqual(captions);
    // One row on a common phone, also while a task adds its button.
    await page.viewport(390, 640);
    shell.progress.report("other", "copy", {
      label: "Copying",
      done: 1,
      total: null,
    });
    flushSync();
    expect(controls()).toHaveLength(captions.length + 1);
    const rows = () =>
      new Set(controls().map((b) => b.getBoundingClientRect().top)).size;
    expect(rows()).toBe(1);

    // Where the names do not fit, only what is in front keeps its name; nothing is cut off.
    const named = () =>
      controls()
        .filter((b) => words(b)?.checkVisibility({ visibilityProperty: true }))
        .map((b) => words(b)?.textContent);
    for (const [width, scale] of [
      [360, 1],
      [320, 1],
      [390, 2],
      [320, 2],
    ] as const) {
      await page.viewport(width, 640);
      document.documentElement.style.setProperty("--text-scale", String(scale));
      await expect.poll(rows).toBe(1);
      if (scale === 2) await expect.poll(named).toEqual(["Apps"]);
      await expect
        .poll(() =>
          Math.max(...controls().map((b) => b.getBoundingClientRect().right)),
        )
        .toBeLessThanOrEqual(width);
      const boxes = controls().map((b) => b.getBoundingClientRect());
      for (const [i, box] of boxes.entries()) {
        expect(box.left).toBeGreaterThanOrEqual(0);
        expect(box.right).toBeLessThanOrEqual(width);
        expect(box.width).toBeGreaterThanOrEqual(44);
        expect(box.height).toBeGreaterThanOrEqual(44);
        for (const other of boxes.slice(i + 1))
          expect(
            other.left >= box.right ||
              other.right <= box.left ||
              other.top >= box.bottom ||
              other.bottom <= box.top,
          ).toBe(true);
      }
    }
    document.documentElement.style.removeProperty("--text-scale");
    await page.viewport(390, 640);
    await expect.poll(() => named().length).toBe(captions.length + 1);
    for (const control of controls()) {
      const shown = words(control);
      // The name a screen reader says holds the words on screen.
      expect(control.getAttribute("aria-label")?.toLowerCase()).toContain(
        shown?.textContent.toLowerCase(),
      );
      expect(shown?.scrollWidth).toBeLessThanOrEqual(shown?.clientWidth ?? 0);
      // And what is drawn above them, such as the house mark, stays clear.
      const icon = control.querySelector(".face > *");
      expect(icon?.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        shown?.getBoundingClientRect().top ?? 0,
      );
    }
  });

  it("keeps_the_phone_bar_inside_the_window_with_letters_of_any_width", async () => {
    await page.viewport(390, 640);
    const shell = await show("de");
    const [module] = manifest.modules;
    if (module) shell.windows.open(module);
    flushSync();
    const bar = document.querySelector<HTMLElement>(".bottom-bar");
    const edges = () => {
      const boxes = [
        ...document.querySelectorAll(".bottom-bar button[aria-label]"),
      ].map((b) => b.getBoundingClientRect());
      return [
        Math.min(...boxes.map((box) => box.left)),
        Math.max(...boxes.map((box) => box.right)),
      ];
    };
    const named = new Set<number>();
    // The fallback font differs between computers; the names fit first, then no more.
    for (let step = 0; step < 24; step += 1) {
      await page.viewport(390, 640);
      bar?.style.setProperty("--type-meta-tracking", `${String(step / 4)}px`);
      await page.viewport(320, 640);
      await expect.poll(() => edges()[0]).toBeGreaterThanOrEqual(0);
      await expect.poll(() => edges()[1]).toBeLessThanOrEqual(320);
      named.add(
        [...document.querySelectorAll(".bottom-bar .caption")].filter((name) =>
          name.checkVisibility({ visibilityProperty: true }),
        ).length,
      );
    }
    expect([...named]).toEqual([5, 1]);
  });

  it("measures_the_phone_bar_again_when_its_font_arrives", async () => {
    await page.viewport(390, 640);
    const shell = await show("de");
    const [module] = manifest.modules;
    if (module) shell.windows.open(module);
    flushSync();
    const bar = document.querySelector<HTMLElement>(".bottom-bar");
    const named = () =>
      [...document.querySelectorAll(".bottom-bar .caption")].filter((name) =>
        name.checkVisibility({ visibilityProperty: true }),
      ).length;
    await expect.poll(named).toBe(5);

    // The lines stay as high as they are, so the size of the bar tells nothing.
    const late = new FontFace("Late", `url(${lateFont})`, {
      sizeAdjust: "220%",
    } as FontFaceDescriptors);
    document.fonts.add(late);
    bar?.style.setProperty("--type-meta", `450 13px/1.3846 Late, sans-serif`);
    await late.load();

    await expect.poll(named).toBe(1);
    document.fonts.delete(late);
  });

  it("marks_what_is_in_front_on_the_phone_bar", async () => {
    await page.viewport(390, 844);
    const shell = await show("en");
    const current = () =>
      [...document.querySelectorAll(".bottom-bar [aria-current='true']")].map(
        (b) => b.getAttribute("aria-label"),
      );

    expect(current()).toEqual(["Home"]);

    const [module] = manifest.modules;
    const id = module ? shell.windows.open(module) : undefined;
    flushSync();
    expect(current()).toEqual(["Open apps"]);

    if (id) await shell.windows.close(id);
    flushSync();
    expect(current()).toEqual(["Home"]);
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
