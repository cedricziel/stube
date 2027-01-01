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

describe("UploadPanel's rows in a narrow panel", () => {
  const LONG = "Rechnung Stadtwerke März 2026 (Kopie).pdf";
  const row = (
    id: string,
    extra: Partial<UploadRow> & Pick<UploadRow, "state">,
  ): UploadRow => ({ id, name: `${id} ${LONG}`, fraction: 0.4, ...extra });
  const rows: UploadRow[] = [
    row("sending", { state: "active" }),
    row("preparing", { state: "active", preparing: 0.2 }),
    row("waiting", { state: "active", note: "Waiting" }),
    row("failed", { state: "failed", error: "No connection" }),
    row("large", { state: "failed", error: "Too large", retryable: false }),
  ];

  /** The panel takes the width of its place, whatever the window has. */
  const panel = async (width: number) => {
    await page.viewport(900, 700);
    const host = document.createElement("div");
    host.style.inlineSize = `${String(width)}px`;
    document.body.append(host);
    render(UploadPanel, {
      target: host,
      props: { rows, onretry: vi.fn(), oncancel: vi.fn() },
    });
    return host;
  };
  const box = (node: Element) => node.getBoundingClientRect();
  const parts = (id: string) => {
    const name = screen.getByText(`${id} ${LONG}`);
    const li = name.closest("li");
    if (!li) throw new Error(`no row ${id}`);
    const cancel = li.querySelector(`[aria-label^="Cancel"]`);
    if (!cancel) throw new Error(`no cancel for ${id}`);
    return { li, name: box(name), cancel: box(cancel) };
  };
  const under = (id: string, selector: string) => {
    const { li, name, cancel } = parts(id);
    const found = li.querySelector(selector);
    if (!found) throw new Error(`no ${selector} in ${id}`);
    expect(box(found).top).toBeGreaterThanOrEqual(name.bottom - 0.5);
    // Only the cancel button shares the name's line.
    expect(cancel.left - name.right).toBeLessThanOrEqual(12);
    return box(found);
  };

  it("puts_what_a_row_says_under_its_name", async () => {
    const host = await panel(320);
    expect(under("sending", '[role="progressbar"]').width).toBeGreaterThan(250);
    under("preparing", ".note");
    under("waiting", ".note");
    under("failed", ".error");
    under("large", ".error");
    const { li } = parts("failed");
    const retry = box(screen.getByRole("button", { name: /^Retry/ }));
    const error = li.querySelector(".error");
    if (!error) throw new Error("no error");
    expect(retry.top).toBeGreaterThanOrEqual(parts("failed").name.bottom - 0.5);
    expect(meet(retry, box(error))).toBe(false);
    expect(host.scrollWidth).toBeLessThanOrEqual(320);
    host.remove();
  });

  it("keeps_the_bar_beside_the_name_in_a_wide_panel", async () => {
    const host = await panel(600);
    const { li, name, cancel } = parts("sending");
    const bar = li.querySelector('[role="progressbar"]');
    if (!bar) throw new Error("no bar");
    expect(box(bar).left).toBeGreaterThanOrEqual(name.right);
    expect(box(bar).right).toBeLessThanOrEqual(cancel.left);
    host.remove();
  });

  it("keeps_the_cancel_button_at_its_size", async () => {
    const wide = await panel(600);
    const size = parts("sending").cancel;
    wide.remove();
    const narrow = await panel(320);
    const now = parts("sending").cancel;
    expect(now.width).toBe(size.width);
    expect(now.height).toBe(size.height);
    narrow.remove();
  });
});
