import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Breadcrumbs } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const items = [
  { label: "Files", href: "/app/files" },
  { label: "Holidays", href: "/app/files/folder/1" },
  { label: "2026" },
];

describe("Breadcrumbs", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onnavigate = vi.fn();
    render(Breadcrumbs, { items, onnavigate });
    const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(nav.querySelectorAll("li")).toHaveLength(3);
    const current = screen.getByText("2026");
    expect(current.getAttribute("aria-current")).toBe("page");
    expect(screen.queryByRole("link", { name: "2026" })).toBeNull();

    await user.tab();
    await user.tab();
    const link = screen.getByRole("link", { name: "Holidays" });
    expect(document.activeElement).toBe(link);
    await user.keyboard("{Enter}");
    expect(onnavigate).toHaveBeenCalledWith(items[1]);
  });

  it("modified_clicks_keep_browser_behaviour", async () => {
    const user = userEvent.setup();
    const onnavigate = vi.fn();
    render(Breadcrumbs, { items, onnavigate });
    await user.keyboard("{Control>}");
    await user.click(screen.getByRole("link", { name: "Files" }));
    expect(onnavigate).not.toHaveBeenCalled();
  });

  it("axe_clean", async () => {
    const { container } = render(Breadcrumbs, { items });
    expect(await axeViolations(container)).toEqual([]);
  });
});
