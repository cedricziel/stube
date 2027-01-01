import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { TextField } from "../../src/index.ts";
import { largeText } from "../large-text.ts";
import { session } from "./touch.ts";

afterEach(() => {
  cleanup();
  document.documentElement.style.removeProperty("--text-scale");
  document.body.style.inlineSize = "";
});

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

it.each([
  // The room a dialog leaves on a phone that is 320 px wide, and half a row.
  [1, 234, 1],
  [2, 234, 2],
  [2, 150, 2],
])(
  "a_date_shows_its_year_at_text_times_%s_in_%s_px",
  async (scale, room, lines) => {
    const touch = (enabled: boolean) =>
      session().send("Emulation.setTouchEmulationEnabled", { enabled });
    await touch(true);
    try {
      largeText(scale);
      document.body.style.inlineSize = `${String(room)}px`;
      const value = "2028-08-28";
      render(TextField, { label: "Haltbar bis", type: "date", value });
      render(TextField, { label: "Name", value: "" });
      const line = screen.getByLabelText("Name").offsetHeight;
      const { offsetHeight } = screen.getByLabelText("Haltbar bis");
      if (lines === 1) expect(offsetHeight).toBe(line);
      else expect(offsetHeight).toBeGreaterThan(line * 1.4);
    } finally {
      await touch(false);
    }
  },
);
