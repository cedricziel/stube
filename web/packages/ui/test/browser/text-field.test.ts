import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { expect, it } from "vitest";
import { TextField } from "../../src/index.ts";
import { session } from "./touch.ts";

it("a_phone_has_no_reason_to_zoom_in_on_a_field", async () => {
  const touch = (enabled: boolean) =>
    session().send("Emulation.setTouchEmulationEnabled", { enabled });
  await touch(true);
  try {
    render(TextField, { label: "Name", value: "" });
    const { fontSize } = getComputedStyle(screen.getByLabelText("Name"));
    // Safari on an iPhone zooms in below this size.
    expect(parseFloat(fontSize)).toBeGreaterThanOrEqual(16);
  } finally {
    await touch(false);
  }
});
