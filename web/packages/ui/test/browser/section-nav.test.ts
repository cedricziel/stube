import "@stube/tokens/tokens.css";
import { render } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import { SectionNav } from "../../src/index.ts";

const sections = [
  { id: "albums", label: "Albums", icon: "grid" },
  { id: "songs", label: "Songs", icon: "music" },
] as const;

test.each(["side", "bar"] as const)(
  "section_nav_%s_says_where_one_is_and_leads_elsewhere",
  (variant) => {
    const onselect = vi.fn();
    const { getByRole } = render(SectionNav, {
      label: "Library",
      sections,
      current: "songs",
      variant,
      onselect,
    });

    getByRole("navigation", { name: "Library" });
    getByRole("button", { name: "Songs", current: "page" });
    const other = getByRole("button", { name: "Albums" });
    expect(other.hasAttribute("aria-current")).toBe(false);
    other.click();
    expect(onselect).toHaveBeenCalledExactlyOnceWith("albums");
  },
);

test("section_nav_bar_is_large_enough_for_a_finger", () => {
  const { getAllByRole } = render(SectionNav, {
    label: "Library",
    sections,
    current: null,
    variant: "bar",
    onselect: () => undefined,
  });

  for (const button of getAllByRole("button"))
    expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
});

test("section_nav_lets_the_owner_reach_each_button_and_clean_up", () => {
  const clean = vi.fn();
  const attach = vi.fn<(el: HTMLElement, id: string) => () => void>(
    () => clean,
  );
  const { getByRole, unmount } = render(SectionNav, {
    label: "Library",
    sections,
    current: null,
    onselect: () => undefined,
    attach,
  });

  expect(attach).toHaveBeenCalledWith(
    getByRole("button", { name: "Albums" }),
    "albums",
  );
  unmount();
  expect(clean).toHaveBeenCalledTimes(2);
});
