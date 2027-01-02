import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import MediaDialogHarness from "./MediaDialogHarness.svelte";

const root = document.documentElement;
afterEach(() => {
  delete root.dataset["theme"];
});

/** What a token is as a computed colour, in the theme of `within`. */
function colour(token: string, within: Element = document.body): string {
  const probe = document.createElement("i");
  probe.style.color = `var(${token})`;
  within.append(probe);
  const { color } = getComputedStyle(probe);
  probe.remove();
  return color;
}

function parts(dialog: HTMLElement) {
  const find = (selector: string): HTMLElement => {
    const found = dialog.querySelector<HTMLElement>(selector);
    if (!found) throw new Error(`no ${selector}`);
    return found;
  };
  return {
    around: [".head", ".description", ".actions"].map(find),
    title: find("h2"),
    description: find(".description"),
    next: find(".actions button"),
    panel: find("[data-panel]"),
  };
}

describe.each(["light", "dark"])("A media dialog in the %s theme", (theme) => {
  it("has_light_words_on_the_dark_ground_and_its_content_in_the_page_theme", () => {
    root.dataset["theme"] = theme;
    render(MediaDialogHarness, { tone: "media" });
    const dialog = screen.getByRole("dialog", { name: "Harbour" });
    const { around, title, description, next, panel } = parts(dialog);

    expect(getComputedStyle(dialog).backgroundColor).toBe(colour("--media"));
    expect(getComputedStyle(title).color).toBe(colour("--on-media"));
    for (const part of around) expect(part.dataset["theme"]).toBe("dark");
    expect(getComputedStyle(description).color).toBe("rgb(184, 173, 160)");
    expect(getComputedStyle(next).color).toBe("rgb(242, 236, 228)");
    // A panel that sets only its ground can be read.
    expect(getComputedStyle(panel).color).toBe(colour("--ink"));
  });
});

it("a_dialog_without_a_tone_keeps_the_theme_of_the_page", () => {
  root.dataset["theme"] = "light";
  render(MediaDialogHarness);
  const dialog = screen.getByRole("dialog", { name: "Harbour" });
  const { around, title, panel } = parts(dialog);

  expect(getComputedStyle(dialog).backgroundColor).toBe(
    colour("--surface-raised"),
  );
  for (const part of around) expect(part.dataset["theme"]).toBeUndefined();
  for (const words of [title, panel])
    expect(getComputedStyle(words).color).toBe(colour("--ink"));
});
