import { expect, it } from "vitest";
import "../../src/shell.css";

it("a_phone_held_sideways_enlarges_no_text", () => {
  expect(
    getComputedStyle(document.documentElement).getPropertyValue(
      "text-size-adjust",
    ),
  ).toBe("100%");
});
