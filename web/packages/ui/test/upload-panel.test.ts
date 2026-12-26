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
    expect(screen.getByText("1 of 4 uploaded, 2 failed")).toBeTruthy();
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

describe("UploadPanel's summary", () => {
  const panel = (rows: UploadRow[]) =>
    render(UploadPanel, { rows, onretry: vi.fn(), oncancel: vi.fn() });
  const failed = (id: string): UploadRow =>
    row({ id, name: `${id}.jpg`, state: "failed", error: "Too large" });

  it("says_that_the_upload_failed_when_nothing_else_is_counted", () => {
    panel([failed("1")]);
    expect(screen.getByText("Upload failed")).toBeTruthy();
    expect(screen.queryByText(/uploaded/)).toBeNull();
  });

  it("counts_several_failed_uploads", () => {
    panel([failed("1"), failed("2"), failed("3")]);
    expect(screen.getByText("3 uploads failed")).toBeTruthy();
  });

  it("counts_the_failed_beside_those_that_worked", () => {
    panel([
      row({ id: "a", state: "done" }),
      row({ id: "b", state: "done" }),
      failed("1"),
      failed("2"),
      failed("3"),
      row({ id: "c", state: "cancelled" }),
    ]);
    expect(screen.getByText("2 of 5 uploaded, 3 failed")).toBeTruthy();
  });

  it("counts_no_uploads_when_all_were_cancelled", () => {
    panel([row({ id: "a", state: "cancelled" })]);
    expect(screen.queryByText(/uploaded|failed/)).toBeNull();
  });
});

describe("UploadPanel while a file is prepared", () => {
  it("shows_how_far_it_is_and_announces_it_once", async () => {
    const view = render(UploadPanel, {
      rows: [row({ fraction: 0, preparing: 0.4 })],
      onretry: vi.fn(),
      oncancel: vi.fn(),
    });
    expect(screen.getByText("Preparing… 40%")).toBeTruthy();
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("button", { name: "Cancel a.jpg" })).toBeTruthy();
    const status = screen.getByRole("status");
    const said = status.textContent;
    expect(said).toBe("Preparing upload");
    await view.rerender({ rows: [row({ fraction: 0, preparing: 0.7 })] });
    expect(screen.getByText("Preparing… 70%")).toBeTruthy();
    // The live region's text stays, so it is said once and not at every step.
    expect(status.textContent).toBe(said);
    await view.rerender({ rows: [row({ fraction: 0.1 })] });
    expect(status.textContent).toBe("");
    expect(screen.getByRole("progressbar")).toBeTruthy();
    expect(await axeViolations(view.container)).toEqual([]);
  });
});

describe("UploadPanel as one line", () => {
  const props = { onretry: vi.fn(), oncancel: vi.fn(), collapsible: true };
  const toggle = () => screen.getByRole("button", { name: /^Uploads/ });

  it("is_one_line_until_it_is_opened", async () => {
    const view = render(UploadPanel, {
      ...props,
      rows: [row({}), row({ id: "2", name: "b.jpg", state: "done" })],
    });
    expect(toggle().textContent).toContain("1 of 2 uploaded");
    expect(toggle().getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText("a.jpg")?.closest("[hidden]")).toBeTruthy();
    const overall = screen.getByRole("progressbar", { name: "All uploads" });
    expect(overall.getAttribute("aria-valuenow")).toBe("75");

    await fireEvent.click(toggle());
    expect(toggle().getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText("a.jpg").closest("[hidden]")).toBeNull();
    expect(await axeViolations(view.container)).toEqual([]);
  });

  it("lists_the_failed_first", () => {
    const failed = row({ id: "2", name: "b.jpg", state: "failed" });
    render(UploadPanel, {
      ...props,
      rows: [row({}), failed, row({ id: "3", name: "c.jpg", state: "done" })],
    });
    const names = [...document.querySelectorAll(".name")].map(
      (name) => name.textContent,
    );
    expect(names).toEqual(["b.jpg", "a.jpg", "c.jpg"]);
  });

  it("opens_by_itself_for_a_failure_and_stays_closed_once_closed", async () => {
    const failed = row({ id: "2", state: "failed", error: "Too large" });
    const view = render(UploadPanel, { ...props, rows: [row({})] });
    await view.rerender({ rows: [row({}), failed] });
    expect(toggle().getAttribute("aria-expanded")).toBe("true");

    await fireEvent.click(toggle());
    await view.rerender({ rows: [row({ fraction: 0.9 }), failed] });
    expect(toggle().getAttribute("aria-expanded")).toBe("false");

    await view.rerender({ rows: [{ ...failed, id: "1" }, failed] });
    expect(toggle().getAttribute("aria-expanded")).toBe("true");
  });
});
