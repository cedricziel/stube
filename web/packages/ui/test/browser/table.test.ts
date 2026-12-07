import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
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

  it("is axe clean", async () => {
    const { container } = render(TableHarness);
    expect(await axeViolations(container)).toEqual([]);
  });
});
