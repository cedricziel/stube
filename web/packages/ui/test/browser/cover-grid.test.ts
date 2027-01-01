import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import CoverGrid from "../../src/CoverGrid.svelte";
import type { CoverItem } from "../../src/index.ts";
import { axeViolations } from "../axe.ts";
import "../../../tokens/dist/tokens.css";

const picture = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="90" height="30"/>',
)}`;
const items: CoverItem[] = [
  { key: "one", title: "One", caption: "2001", cover: picture, marker: "New" },
  { key: "two", title: "Two", caption: "2002", cover: null },
];

function show(props: { onmenu?: () => boolean } = {}) {
  const onopen = vi.fn();
  const { container } = render(CoverGrid, {
    items,
    icon: "photos",
    onopen,
    ...props,
  });
  return { container, onopen };
}

describe("CoverGrid", () => {
  it("reads_the_words_of_a_tile_and_not_its_picture", async () => {
    const { container } = show();

    expect(
      screen
        .getAllByRole("button")
        .map((tile) => tile.textContent.replace(/\s+/g, " ").trim()),
    ).toEqual(["One New 2001", "Two 2002"]);
    expect(screen.queryByRole("img")).toBeNull();
    expect(await axeViolations(container)).toEqual([]);
  });

  it("shows_people_round_with_only_their_name", async () => {
    const { container } = render(CoverGrid, {
      items: [{ key: "anna", title: "Anna", cover: picture }],
      icon: "people",
      shape: "round",
      onopen: vi.fn(),
    });

    const tile = screen.getByRole("button", { name: "Anna" });
    expect(tile.children).toHaveLength(2);
    const cover = tile.children[0];
    if (!cover) throw new Error("no cover");
    const { width } = cover.getBoundingClientRect();
    expect(
      Number.parseFloat(getComputedStyle(cover).borderTopLeftRadius),
    ).toBeGreaterThanOrEqual(width / 2);
    expect(await axeViolations(container)).toEqual([]);
  });

  it("opens_the_tile_that_was_pressed", async () => {
    const { onopen } = show();

    await userEvent.click(screen.getByRole("button", { name: /Two/ }));

    expect(onopen).toHaveBeenCalledExactlyOnceWith("two");
  });

  it("asks_for_the_menu_of_the_tile", async () => {
    const onmenu = vi.fn(() => true);
    show({ onmenu });

    await userEvent.click(screen.getByRole("button", { name: /Two/ }), {
      button: "right",
    });

    expect(onmenu).toHaveBeenCalledExactlyOnceWith("two", {
      x: expect.any(Number) as number,
      y: expect.any(Number) as number,
    });
  });

  it("keeps_the_same_square_with_and_without_a_picture", async () => {
    const { container } = show();
    const image = container.querySelector("img");
    if (!image) throw new Error("no picture");
    expect(image.loading).toBe("lazy");
    const sizes = () =>
      [...container.querySelectorAll("button > :first-child")].map((cover) => {
        const { width, height } = cover.getBoundingClientRect();
        return [width, height];
      });
    const before = sizes();
    await image.decode();

    const [with_, without] = sizes();
    expect([with_, without]).toEqual(before);
    expect(with_).toEqual(without);
    expect(with_?.[0]).toBeCloseTo(with_?.[1] ?? 0);
  });
});
