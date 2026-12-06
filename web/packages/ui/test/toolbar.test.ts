import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { axeViolations } from "./axe.ts";
import ToolbarHarness from "./ToolbarHarness.svelte";

describe("Toolbar", () => {
  it("roving_tabindex", async () => {
    const user = userEvent.setup();
    render(ToolbarHarness);
    expect(screen.getByRole("toolbar", { name: "Formatting" })).toBeTruthy();
    const name = (): string | null | undefined =>
      document.activeElement?.getAttribute("aria-label") ??
      document.activeElement?.textContent.trim();

    await user.tab();
    expect(name()).toBe("Bold");
    // Disabled items are skipped; the ends do not wrap.
    await user.keyboard("{ArrowRight}");
    expect(name()).toBe("Link");
    await user.keyboard("{End}");
    expect(name()).toBe("Clear");
    await user.keyboard("{ArrowRight}");
    expect(name()).toBe("Clear");

    // One tab stop: Tab leaves, Shift+Tab comes back to the last item used.
    await user.tab();
    expect(name()).toBe("After");
    await user.tab({ shift: true });
    expect(name()).toBe("Clear");
    await user.keyboard("{Home}");
    expect(name()).toBe("Bold");
  });

  it("skips_overlay_content_and_leaves_text_keys_alone", async () => {
    const user = userEvent.setup();
    render(ToolbarHarness, { withMore: true });
    const name = (): string | null | undefined =>
      document.activeElement?.getAttribute("aria-label") ??
      document.activeElement?.textContent.trim();
    await user.tab();
    await user.keyboard("{End}");
    expect(name()).toBe("More");
    expect(
      screen.getByRole("button", { name: "More" }).getAttribute("tabindex"),
    ).toBe("0");

    // Inside a text field, arrows move the caret, not the focus.
    await user.keyboard("{ArrowLeft}");
    expect(name()).toBe("Find");
    await user.keyboard("ab{ArrowLeft}");
    expect(name()).toBe("Find");
  });

  it("axe_clean", async () => {
    const { container } = render(ToolbarHarness);
    expect(await axeViolations(container)).toEqual([]);
  });
});
