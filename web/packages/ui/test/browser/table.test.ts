import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../axe.ts";
import TableHarness from "../TableHarness.svelte";

describe("Table", () => {
  it("sorts, filters and selects from the keyboard", async () => {
    render(TableHarness);
    const sortButton = screen.getByRole("button", { name: "Name" });
    const header = (): HTMLElement =>
      screen.getByRole("columnheader", { name: "Name" });

    sortButton.focus();
    expect(document.activeElement).toBe(sortButton);
    await userEvent.keyboard("{Enter}");
    expect(header().getAttribute("aria-sort")).toBe("ascending");
    await userEvent.keyboard(" ");
    expect(header().getAttribute("aria-sort")).toBe("descending");

    // Tab follows DOM order from the header into the filter row.
    await userEvent.keyboard("{Tab}");
    const filter = screen.getByRole("searchbox", { name: "Filter Name" });
    expect(document.activeElement).toBe(filter);
    await userEvent.keyboard("alp");
    expect((filter as HTMLInputElement).value).toBe("alp");
    await vi.waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Clear all filters" }),
      ).toBeTruthy();
    });

    const box = screen.getAllByRole("checkbox", { name: "Select row" })[0];
    if (!box) throw new Error("expected a row checkbox");
    box.focus();
    await userEvent.keyboard(" ");
    expect(screen.getByRole("status").textContent).toContain("1 selected");
  });

  it("leaves out what a row does not have in a narrow window", async () => {
    await page.viewport(390, 700);
    render(TableHarness, {
      rows: [
        { id: "a", name: "Alpha", count: 3 },
        { id: "b", name: "Beta", count: null },
      ],
    });
    const labels = [...document.querySelectorAll<HTMLElement>("tbody dt")];
    expect(labels.map((label) => label.checkVisibility())).toEqual([
      true,
      false,
    ]);
    const rows = [...document.querySelectorAll<HTMLElement>("tr.detail")];
    expect(rows.map((row) => row.checkVisibility())).toEqual([true, false]);
    await page.viewport(1000, 700);
  });

  it("puts each total below its column, and lists them in a narrow window", async () => {
    await page.viewport(1000, 700);
    render(TableHarness, {
      summary: { scope: "Total of 2 loaded", cells: { count: "42" } },
    });
    const total = screen.getByRole("cell", { name: "42" });
    const header = screen.getByRole("columnheader", { name: "Count" });
    const edges = (element: HTMLElement) => {
      const { left, right } = element.getBoundingClientRect();
      return [left, right];
    };
    expect(edges(total)).toEqual(edges(header));

    await page.viewport(390, 700);
    expect(total.checkVisibility()).toBe(false);
    const listed = screen
      .getAllByText("42")
      .filter((element) => element.checkVisibility());
    expect(listed.map((element) => element.tagName)).toEqual(["DD"]);
    await page.viewport(1000, 700);
  });

  it("is axe clean", async () => {
    const { container } = render(TableHarness);
    expect(await axeViolations(container)).toEqual([]);
  });
});
