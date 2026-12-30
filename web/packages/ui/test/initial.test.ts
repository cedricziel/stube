import { render } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Initial from "../src/Initial.svelte";

describe("Initial", () => {
  it.each([
    ["ada", "A"],
    ["  émile", "É"],
    ["𝔷ora", "𝔷"],
    ["", "?"],
  ])("draws_the_first_letter_of_%j", (name, letter) => {
    const { container } = render(Initial, { name });

    expect(container.textContent.trim()).toBe(letter);
  });

  it("is_not_read_aloud", () => {
    const { container } = render(Initial, { name: "Ada" });

    expect(container.firstElementChild?.getAttribute("aria-hidden")).toBe(
      "true",
    );
  });
});
