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

describe("UploadPanel as one line in a window", () => {
  it("opens_to_at_most_a_third_of_the_window", async () => {
    await page.viewport(390, 600);
    const host = document.createElement("div");
    host.style.cssText = "display:flex;flex-direction:column;height:600px";
    document.body.append(host);
    const rows: UploadRow[] = Array.from({ length: 20 }, (_, i) => ({
      id: String(i),
      name: `${String(i)}.jpg`,
      fraction: 1,
      state: "failed",
      error: "Too large",
    }));
    render(UploadPanel, {
      target: host,
      props: { rows, onretry: vi.fn(), oncancel: vi.fn(), collapsible: true },
    });
    const panel = screen.getByRole("region", { name: "Uploads" });
    await expect
      .poll(() => panel.getBoundingClientRect().height)
      .toBeGreaterThan(100);
    expect(panel.getBoundingClientRect().height).toBeLessThanOrEqual(200);
    host.remove();
  });
});

describe("UploadPanel's notes", () => {
  it("sit_under_their_own_name_with_more_room_between_files", async () => {
    await page.viewport(390, 844);
    const row = (id: string): UploadRow => ({
      id,
      name: `${id}.jpg`,
      fraction: 1,
      state: "done",
      note: `Already there (${id})`,
    });
    render(UploadPanel, {
      rows: [row("a"), row("b")],
      onretry: vi.fn(),
      oncancel: vi.fn(),
    });
    const box = (text: string) =>
      screen.getByText(text).getBoundingClientRect();
    const own = box("Already there (a)").top - box("a.jpg").bottom;
    const next = box("b.jpg").top - box("Already there (a)").bottom;
    expect(own).toBeLessThan(next);
  });
});
