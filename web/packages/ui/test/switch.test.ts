import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Switch } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

describe("Switch", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    render(Switch, { label: "Dark theme", onchange });
    const control = screen.getByRole("switch", { name: "Dark theme" });
    expect(control.getAttribute("aria-checked")).toBe("false");

    await user.tab();
    await user.keyboard(" ");
    expect(control.getAttribute("aria-checked")).toBe("true");
    await user.keyboard("{Enter}");
    expect(control.getAttribute("aria-checked")).toBe("false");
    await user.click(screen.getByText("Dark theme"));
    expect(control.getAttribute("aria-checked")).toBe("true");
    expect(onchange.mock.calls).toEqual([[true], [false], [true]]);
  });

  it("a_description_describes_the_switch", async () => {
    const { container } = render(Switch, {
      label: "Photos",
      description: "Can read: Files",
    });
    expect(
      screen.getByRole("switch", {
        name: "Photos",
        description: "Can read: Files",
      }),
    ).toBeTruthy();
    expect(await axeViolations(container)).toEqual([]);
  });

  it("axe_clean", async () => {
    const { container } = render(Switch, {
      label: "Notifications",
      checked: true,
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});
