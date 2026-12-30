import { render, screen } from "@testing-library/svelte";
import { expect, it } from "vitest";
import "../../../tokens/dist/tokens.css";
import Switch from "../../src/Switch.svelte";

it("starts the description under the name", () => {
  render(Switch, { label: "Photos", description: "Can read: Files" });
  const name = screen.getByText("Photos").getBoundingClientRect();
  const line = screen.getByText("Can read: Files").getBoundingClientRect();
  expect(line.left).toBe(name.left);
  expect(line.top).toBeGreaterThanOrEqual(name.bottom);
});
