import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { axeViolations } from "../axe.ts";
import GridHarness from "./GridHarness.svelte";

const active = (): string | null | undefined => {
  const id = screen.getByRole("listbox").getAttribute("aria-activedescendant");
  return id ? document.getElementById(id)?.textContent.trim() : undefined;
};

describe("GridView", () => {
  it("keyboard_and_roles", async () => {
    render(GridHarness);
    screen.getByRole("listbox", { name: "Photos" }).focus();
    // 400 px wide with 100 px cells: four columns.
    await userEvent.keyboard("{ArrowRight}");
    expect(active()).toBe("Photo 2");
    await userEvent.keyboard("{ArrowDown}");
    expect(active()).toBe("Photo 6");
    await userEvent.keyboard("{Shift>}{ArrowLeft}{/Shift}");
    expect(
      screen
        .getAllByRole("option", { selected: true })
        .map((o) => o.textContent.trim()),
    ).toEqual(["Photo 5", "Photo 6"]);
  });

  it("arrows_stop_at_the_edges", async () => {
    render(GridHarness);
    screen.getByRole("listbox").focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight}{ArrowUp}");
    expect(active()).toBe("Photo 3");
    await userEvent.keyboard("{Alt>}{ArrowLeft}{/Alt}");
    expect(active()).toBe("Photo 3");
  });

  it("renders_only_visible_rows", () => {
    render(GridHarness);
    // Three visible rows of four, plus overscan.
    expect(screen.getAllByRole("option").length).toBeLessThanOrEqual(6 * 4);
  });

  it("axe_clean", async () => {
    const { container } = render(GridHarness);
    expect(await axeViolations(container)).toEqual([]);
  });
});
