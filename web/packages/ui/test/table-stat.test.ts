import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "./axe.ts";
import TableHarness from "./TableHarness.svelte";
import TableOptionsHarness from "./TableOptionsHarness.svelte";
import Stat from "../src/Stat.svelte";
import StatGrid from "../src/StatGrid.svelte";

describe("Table", () => {
  it("sorts through the header button and marks aria-sort", async () => {
    const user = userEvent.setup();
    render(TableHarness);
    const header = (): HTMLElement =>
      screen.getByRole("columnheader", { name: "Name" });
    expect(header().getAttribute("aria-sort")).toBe("none");

    await user.click(screen.getByRole("button", { name: "Name" }));
    expect(header().getAttribute("aria-sort")).toBe("ascending");

    await user.click(screen.getByRole("button", { name: "Name" }));
    expect(header().getAttribute("aria-sort")).toBe("descending");

    // A non-sortable column stays a plain header, not a button.
    expect(screen.queryByRole("button", { name: "Count" })).toBeNull();
  });

  it("debounces column filters and clears them", async () => {
    const user = userEvent.setup();
    const onFiltersChange = vi.fn();
    render(TableHarness, { onFiltersChange });
    const input = screen.getByRole("searchbox", { name: "Filter Name" });

    await user.type(input, "alp");
    await waitFor(() => {
      expect(onFiltersChange).toHaveBeenLastCalledWith({ name: "alp" });
    });
    expect((input as HTMLInputElement).value).toBe("alp");

    await user.click(screen.getByRole("button", { name: "Clear all filters" }));
    await waitFor(() => {
      expect(onFiltersChange).toHaveBeenLastCalledWith({});
    });
    expect((input as HTMLInputElement).value).toBe("");
  });

  it("renders a summary row with its scope", () => {
    render(TableHarness, {
      summary: { scope: "Total of 2 loaded", cells: { count: "4" } },
    });
    expect(
      screen.getByRole("rowheader", { name: "Total of 2 loaded" }),
    ).toBeTruthy();
    expect(screen.getByRole("cell", { name: "4" })).toBeTruthy();
  });

  it("shows zero for a total it was not given", () => {
    render(TableHarness, {
      summary: { scope: "Total of 0 loaded", cells: {} },
    });
    expect(screen.getByRole("cell", { name: "0" })).toBeTruthy();
  });

  it("selects rows with checkboxes and announces the count", async () => {
    const user = userEvent.setup();
    render(TableHarness);
    const boxes = (): HTMLElement[] =>
      screen.getAllByRole("checkbox", { name: "Select row" });
    expect(boxes()).toHaveLength(2);
    const first = boxes()[0] as HTMLInputElement;
    const second = boxes()[1] as HTMLInputElement;

    await user.click(first);
    expect(screen.getByRole("status").textContent).toContain("1 selected");
    expect((boxes()[0] as HTMLInputElement).checked).toBe(true);

    await user.click(second);
    expect(screen.getByRole("status").textContent).toContain("2 selected");

    await user.click(first);
    expect(screen.getByRole("status").textContent).toContain("1 selected");
    expect((boxes()[0] as HTMLInputElement).checked).toBe(false);
  });

  it("exports the current filters and sort", async () => {
    const user = userEvent.setup();
    render(TableHarness);
    await user.click(
      screen.getByRole("button", { name: "Export current filters as CSV" }),
    );
    expect(screen.getByText("Exported")).toBeTruthy();
  });

  it("renders empty, custom empty and loading states in the table frame", async () => {
    const { rerender } = render(TableHarness, { rows: [] });
    expect(screen.getByText("No results")).toBeTruthy();

    await rerender({ rows: [], customEmpty: true });
    expect(screen.getByText("No inventory yet")).toBeTruthy();

    await rerender({ rows: [], loading: true });
    expect(screen.getByText("Loading…").getAttribute("aria-busy")).toBe("true");

    await rerender({
      rows: [{ id: "a", name: "Alpha", count: 3 }],
      loading: true,
    });
    expect(screen.getByText("Loading more…").getAttribute("aria-busy")).toBe(
      "true",
    );
  });

  it("hides selection and filters unless asked and renders rich cells and row actions", () => {
    render(TableOptionsHarness);
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(screen.getByRole("columnheader", { name: "Manage" })).toBeTruthy();
    expect(screen.getByTestId("rich-cell").textContent).toBe("name:Alpha");
    expect(screen.getByRole("button", { name: "Open Alpha" })).toBeTruthy();
    expect(
      screen.getByRole("rowheader", { name: "Total of 1 loaded" }),
    ).toBeTruthy();
  });

  it("opens a row at its first value and anywhere on it, but not at a control or marked words", async () => {
    const onopen = vi.fn();
    const { container } = render(TableHarness, { onopen });
    const alpha = screen.getByRole("button", { name: "Open Alpha" });
    expect(alpha.textContent).toBe("Alpha");
    await fireEvent.click(alpha);
    expect(onopen).toHaveBeenCalledTimes(1);

    const row = alpha.closest("tr");
    const count = row?.querySelector(".align-end");
    const below = row?.nextElementSibling?.querySelector("dd");
    if (!count || !below) throw new Error("no value");
    for (const place of [count, below]) {
      alpha.blur();
      await fireEvent.click(place);
      expect(document.activeElement).toBe(alpha);
    }
    expect(onopen).toHaveBeenCalledTimes(3);
    expect(onopen).toHaveBeenLastCalledWith(
      expect.objectContaining({ name: "Alpha" }),
    );

    for (const box of screen.getAllByRole("checkbox"))
      await fireEvent.click(box);
    getSelection()?.selectAllChildren(count);
    await fireEvent.click(count);
    getSelection()?.removeAllRanges();
    expect(onopen).toHaveBeenCalledTimes(3);
    expect(await axeViolations(container)).toEqual([]);
  });

  it("is axe clean", async () => {
    const { container } = render(TableHarness);
    expect(await axeViolations(container)).toEqual([]);
  });
});

describe("Stat", () => {
  it("formats values and announces delta direction", () => {
    render(Stat, {
      label: "Storage",
      value: 1234.5,
      unit: "GB",
      locale: "en-US",
      delta: -2,
    });
    expect(screen.getByText("1,234.5 GB")).toBeTruthy();
    expect(screen.getByText("Decrease 2 GB")).toBeTruthy();
  });

  it("states an unchanged delta instead of leaving it blank", () => {
    render(Stat, { label: "Files", value: 4, delta: 0 });
    expect(screen.getByText("No change")).toBeTruthy();
  });

  it("keeps loading state and link accessible", () => {
    render(Stat, {
      label: "Photos",
      value: 12,
      href: "/photos",
      loading: true,
    });
    expect(
      screen.getByRole("link", { name: "Photos: 12" }).getAttribute("href"),
    ).toBe("/photos");
    expect(screen.getByRole("status").getAttribute("aria-label")).toBe(
      "Loading Photos",
    );
  });

  it("renders StatGrid variants", () => {
    render(StatGrid, {
      columns: 4,
      variant: "compact",
      stats: [
        { label: "Files", value: 4 },
        { label: "Size", value: "2 GB" },
      ],
    });
    expect(screen.getByText("Files")).toBeTruthy();
    expect(screen.getByText("2 GB")).toBeTruthy();
  });
});
