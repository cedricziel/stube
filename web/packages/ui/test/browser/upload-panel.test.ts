import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { UploadPanel, type UploadRow } from "../../src/index.ts";

const NAME =
  "Holiday at the lake, the long evening on the jetty 2026-07-12 (1).mp4";

describe("UploadPanel at phone width", () => {
  it("a_long_message_never_hides_the_file_name", async () => {
    await page.viewport(390, 844);
    const rows: UploadRow[] = [
      {
        id: "1",
        name: NAME,
        fraction: 0,
        state: "failed",
        error: "Not a photo or video that Photos can show",
      },
    ];
    render(UploadPanel, { rows, onretry: vi.fn(), oncancel: vi.fn() });
    const name = screen.getByText(NAME).getBoundingClientRect();
    const message = screen
      .getByText("Not a photo or video that Photos can show")
      .getBoundingClientRect();
    expect(name.width).toBeGreaterThan(200);
    expect(message.top).toBeGreaterThanOrEqual(name.bottom);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });
});
