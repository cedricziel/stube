import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { UploadPanel, type UploadRow } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const row = (over: Partial<UploadRow>): UploadRow => ({
  id: "1",
  name: "a.jpg",
  fraction: 0.5,
  state: "active",
  ...over,
});

describe("UploadPanel", () => {
  it("rows_show_progress_and_failures", async () => {
    const onretry = vi.fn();
    const oncancel = vi.fn();
    const { container } = render(UploadPanel, {
      rows: [
        row({}),
        row({ id: "2", name: "b.jpg", state: "done", note: "Already there" }),
        row({ id: "3", name: "c.jpg", state: "failed", error: "Too large" }),
        row({
          id: "4",
          name: "d.pdf",
          state: "failed",
          error: "Not a photo",
          retryable: false,
        }),
        row({ id: "5", name: "e.jpg", state: "cancelled" }),
      ],
      onretry,
      oncancel,
    });

    expect(screen.getByRole("region", { name: "Uploads" })).toBeTruthy();
    expect(screen.getByText("1 of 2 uploaded")).toBeTruthy();
    expect(
      screen
        .getByRole("progressbar", { name: "a.jpg uploaded" })
        .getAttribute("aria-valuenow"),
    ).toBe("50");
    expect(screen.getByText("Already there")).toBeTruthy();
    expect(screen.getByText("Too large")).toBeTruthy();
    expect(screen.getByText("Cancelled")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Retry d.pdf" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Cancel b.jpg" })).toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: "Retry c.jpg" }));
    await fireEvent.click(screen.getByRole("button", { name: "Cancel a.jpg" }));
    expect(onretry).toHaveBeenCalledWith("3");
    expect(oncancel).toHaveBeenCalledWith("1");
    expect(await axeViolations(container)).toEqual([]);
  });

  it("a_cancelled_row_says_its_note", () => {
    render(UploadPanel, {
      rows: [row({ state: "cancelled", note: "Kept in your library" })],
      onretry: vi.fn(),
      oncancel: vi.fn(),
    });
    expect(screen.getByText("Kept in your library")).toBeTruthy();
    expect(screen.queryByText("Cancelled")).toBeNull();
  });

  it("clear_is_offered_once_nothing_is_active", async () => {
    const onclear = vi.fn();
    const failed = row({ id: "2", state: "failed", error: "Too large" });
    const { rerender } = render(UploadPanel, {
      rows: [row({}), failed],
      onretry: vi.fn(),
      oncancel: vi.fn(),
      onclear,
    });
    expect(screen.queryByRole("button", { name: "Clear list" })).toBeNull();

    await rerender({ rows: [failed, row({ state: "done" })] });
    await fireEvent.click(screen.getByRole("button", { name: "Clear list" }));
    expect(onclear).toHaveBeenCalledOnce();
  });

  it("pause_is_optional", async () => {
    const onpause = vi.fn();
    const props = { rows: [row({})], onretry: vi.fn(), oncancel: vi.fn() };
    const { rerender } = render(UploadPanel, props);
    expect(screen.queryByRole("button", { name: "Pause uploads" })).toBeNull();

    await rerender({ onpause });
    await fireEvent.click(
      screen.getByRole("button", { name: "Pause uploads" }),
    );
    expect(onpause).toHaveBeenCalledWith(true);

    await rerender({ paused: true });
    await fireEvent.click(
      screen.getByRole("button", { name: "Resume uploads" }),
    );
    expect(onpause).toHaveBeenLastCalledWith(false);
  });
});
