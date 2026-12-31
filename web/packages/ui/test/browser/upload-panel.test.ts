import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { loadUiTexts, UploadPanel, type UploadRow } from "../../src/index.ts";
import UploadTextsHarness from "./UploadTextsHarness.svelte";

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

/** The boxes of what is painted: each line of a text, or the whole of a control. */
const lines = (node: Node): DOMRect[] => {
  const range = document.createRange();
  range.selectNodeContents(node);
  return [...range.getClientRects()].filter((rect) => rect.width > 0);
};
const meet = (a: DOMRect, b: DOMRect): boolean =>
  a.left < b.right - 0.5 &&
  b.left < a.right - 0.5 &&
  a.top < b.bottom - 0.5 &&
  b.top < a.bottom - 0.5;

describe("UploadPanel's header on a narrow window", () => {
  const row = (id: string, state: UploadRow["state"]): UploadRow => ({
    id,
    name: `${id}.jpg`,
    fraction: 0.4,
    state,
  });

  it.each(
    ["en", "de"].flatMap((locale) =>
      [320, 390].flatMap((width) => [
        {
          locale,
          width,
          what: "uploading",
          progress: false,
          rows: [row("a", "done"), row("b", "failed"), row("c", "active")],
        },
        {
          locale,
          width,
          what: "over",
          progress: false,
          rows: [row("a", "done"), row("b", "failed"), row("c", "failed")],
        },
        {
          locale,
          width,
          what: "sending",
          progress: true,
          rows: [row("b", "failed"), row("c", "active"), row("d", "active")],
        },
      ]),
    ),
  )(
    "$locale $width $what: nothing covers the counts",
    async ({ locale, width, progress, rows }) => {
      await page.viewport(width, 700);
      render(UploadTextsHarness, {
        texts: await loadUiTexts(locale),
        rows,
        progress,
      });
      const header = document.querySelector("header");
      const toggle = header?.querySelector(".toggle");
      const count = toggle?.querySelector(".count");
      if (!header || !toggle || !count) throw new Error("no header");
      const counts = lines(count);
      const others = [
        ...header.querySelectorAll(
          '[role="progressbar"], .percent, button:not(.toggle)',
        ),
      ].map((node) => node.getBoundingClientRect());
      expect(counts.length).toBeGreaterThan(0);
      for (const line of counts) {
        expect(line.right).toBeLessThanOrEqual(
          toggle.getBoundingClientRect().right + 0.5,
        );
        for (const other of others) expect(meet(line, other)).toBe(false);
      }
      // The counts stand under the title, not beside it.
      const title = [...toggle.childNodes].find(
        (node) =>
          node.textContent?.trim() &&
          node !== count &&
          !(node instanceof Element && node.classList.contains("chevron")),
      );
      if (!title) throw new Error("no title");
      expect(Math.min(...counts.map((r) => r.top))).toBeGreaterThanOrEqual(
        Math.max(...lines(title).map((r) => r.bottom)) - 0.5,
      );
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    },
  );
});
