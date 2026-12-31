import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { loadUiTexts } from "@stube/ui";
import TextsHarness from "./TextsHarness.svelte";

describe("the texts of the shared components", () => {
  it("speaks_the_language_its_window_provides", async () => {
    render(TextsHarness, { texts: await loadUiTexts("de-AT") });

    expect(screen.getByLabelText("Wird geladen")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Neu laden" })).toBeTruthy();
    expect(screen.getByText("Upload fehlgeschlagen")).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "brief.pdf noch einmal versuchen" }),
    ).toBeTruthy();
  });

  it("writes_the_uploads_percentage_as_the_language_does", async () => {
    render(TextsHarness, {
      texts: await loadUiTexts("de"),
      sending: true,
    });

    expect(
      screen.getByText("44 %", { normalizer: (text) => text.trim() }),
    ).toBeTruthy();
  });

  it("stays_english_in_a_window_that_provides_nothing", () => {
    render(TextsHarness);

    expect(screen.getByLabelText("Loading")).toBeTruthy();
    expect(screen.getByText("Upload failed")).toBeTruthy();
  });

  it("uses_german_for_both_forms_and_english_for_the_rest", async () => {
    const german = await loadUiTexts("de");
    expect(await loadUiTexts("de-x-formal")).toBe(german);
    expect((await loadUiTexts("fr")).loading).toBe("Loading");
    expect((await loadUiTexts("den")).loading).toBe("Loading");
  });
});
