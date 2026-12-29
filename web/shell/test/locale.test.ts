import { describe, expect, it } from "vitest";
import { localeFor } from "../src/context/locale.ts";
import { sessionFixture, shellFixture } from "./fixtures.ts";

describe("language of the shell", () => {
  it("follows the browser without a choice", () => {
    expect(localeFor(null, "de-AT")).toBe("de-AT");
    expect(localeFor(null, "fr")).toBe("fr");
  });

  it.each([
    ["en", "de-DE", "en"],
    ["de-x-formal", "de-AT", "de-x-formal"],
    // The device's formats stay where they are of the chosen language.
    ["en", "en-GB", "en-GB"],
    ["de", "de-AT", "de-AT"],
    // Tags from a newer server.
    ["de-x-simple", "en-US", "de"],
    ["fr", "en-US", "en-US"],
  ])("uses the account's choice %s on %s", (choice, device, locale) => {
    expect(localeFor(choice, device)).toBe(locale);
  });

  it("gives windows the account's choice", () => {
    const { shell } = shellFixture(() => Promise.resolve(new Response()), {
      session: { ...sessionFixture, language: "de-x-formal" },
    });
    expect(shell.locale).toBe("de-x-formal");
  });
});
