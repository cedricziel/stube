import { afterEach, describe, expect, it } from "vitest";
import { inLanguage } from "../src/boot/names.ts";
import { deviceLocale } from "../src/context/locale.ts";
import { keyLabel } from "../src/keys/keys.ts";
import { loadTexts, texts } from "../src/texts/index.ts";
import { filesFixture, manifestFixture } from "./fixtures.ts";

afterEach(() => loadTexts("en"));

describe("the desktop's texts", () => {
  it.each([
    ["de", "de", "Öffne eine App über das Startmenü."],
    ["de-AT", "de", "Öffne eine App über das Startmenü."],
    ["de-x-formal", "de", "Öffnen Sie eine App über das Startmenü."],
    ["en-GB", "en", "Open an app from the launcher."],
    ["fr", "en", "Open an app from the launcher."],
  ])("speaks %s as %s", async (locale, language, advice) => {
    expect(await loadTexts(locale)).toBe(language);
    expect(texts().desktop.noneAdvice).toBe(advice);
  });

  it("never says du to a person who chose Sie", async () => {
    await loadTexts("de-x-formal");
    const said = JSON.stringify(texts(), (_, value: unknown) =>
      typeof value === "function"
        ? (value as (...a: unknown[]) => string)("x", "left")
        : value,
    );
    expect(said).not.toMatch(
      /(?<!\p{L})(du|dich|dir|dein\p{L}*|bist|öffne|schließe|schalte|versuch|prüfe|sichere|sieh|schaffe|wähle|brich)(?!\p{L})/iu,
    );
  });

  it("names the keys of a German keyboard", async () => {
    await loadTexts("de");
    expect(keyLabel("Mod+K", false)).toBe("Strg+K");
    expect(keyLabel("Mod+K", true)).toBe("⌘K");
  });
});

describe("the names of apps", () => {
  const files = filesFixture();
  const named = (names: Record<string, string>) =>
    inLanguage(
      {
        ...manifestFixture,
        modules: [
          {
            ...files,
            surface: {
              ...files.surface,
              nav: { name: "Files", icon: "files", names },
            },
          },
        ],
      },
      "de-x-formal",
    ).modules[0]?.surface.nav?.name;

  it("takes the closest language and falls back to the one name", () => {
    expect(named({ de: "Dateien" })).toBe("Dateien");
    expect(named({ de: "Dateien", "de-x-formal": "Akten" })).toBe("Akten");
    expect(named({ fr: "Fichiers" })).toBe("Files");
  });
});

describe("the language of the device", () => {
  it.each([
    [["fr", "de-AT", "en"], "de-AT"],
    [["en-GB", "de"], "en-GB"],
    [["fr", "en"], "fr"],
    [["fr"], "fr"],
  ])("reads %j as %s", (languages, locale) => {
    expect(deviceLocale(languages)).toBe(locale);
  });
});
