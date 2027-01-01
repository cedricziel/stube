import "../../../tokens/dist/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import {
  Button,
  IconButton,
  RadioGroup,
  Select,
  TextField,
} from "../../src/index.ts";
import { text } from "../snippet.ts";
import MenuHarness from "./MenuHarness.svelte";
import { finger, point, touch } from "./touch.ts";

afterEach(async () => {
  await touch(false);
});

const box = (element: Element): DOMRect => element.getBoundingClientRect();

describe("Touch targets", () => {
  it("Button grows to touch size at md and sm and keeps mouse sizes", async () => {
    render(Button, { children: text("Save") });
    render(Button, { children: text("Small"), size: "sm" });
    const [md, sm] = screen.getAllByRole("button");
    if (!md || !sm) throw new Error("Missing button");
    expect(box(md).height).toBe(36);
    expect(box(sm).height).toBe(28);

    await touch(true);
    expect(box(md).height).toBeGreaterThanOrEqual(44);
    expect(box(sm).height).toBeGreaterThanOrEqual(44);

    await touch(false);
    expect(box(md).height).toBe(36);
    expect(box(sm).height).toBe(28);
  });

  it("IconButton grows to touch size and keeps its mouse size", async () => {
    render(IconButton, { label: "Close preview", icon: "close" });
    const button = screen.getByRole("button", { name: "Close preview" });
    expect([box(button).width, box(button).height]).toEqual([36, 36]);

    await touch(true);
    expect(box(button).width).toBeGreaterThanOrEqual(44);
    expect(box(button).height).toBeGreaterThanOrEqual(44);

    await touch(false);
    expect([box(button).width, box(button).height]).toEqual([36, 36]);
  });

  it("Menu items grow to touch size and keep their mouse height", async () => {
    render(MenuHarness, { onselect: () => undefined });
    await userEvent.click(screen.getByRole("button", { name: "Actions" }));
    const item = screen.getByRole("menuitem", { name: "Rename" });
    const mouse = box(item).height;
    expect(mouse).toBeLessThan(44);

    await touch(true);
    expect(box(item).height).toBeGreaterThanOrEqual(44);

    await touch(false);
    expect(box(item).height).toBe(mouse);
  });

  it("Select and its open list grow to touch size and keep mouse sizes", async () => {
    render(Select, {
      label: "Calendar",
      options: [
        { value: "one", label: "Private" },
        { value: "two", label: "Household" },
      ],
      value: "one",
    });
    const combo = screen.getByRole("combobox", { name: "Calendar" });
    const mouseCombo = box(combo).height;
    expect(mouseCombo).toBeLessThan(44);
    await userEvent.click(combo);
    const option = screen.getByRole("option", { name: "Private" });
    const mouseOption = box(option).height;
    expect(mouseOption).toBeLessThan(44);

    await touch(true);
    expect(box(combo).height).toBeGreaterThanOrEqual(44);
    for (const one of screen.getAllByRole("option"))
      expect(box(one).height).toBeGreaterThanOrEqual(44);

    await touch(false);
    expect(box(combo).height).toBe(mouseCombo);
    expect(box(option).height).toBe(mouseOption);
  });

  it("TextField grows to touch size and keeps its mouse height", async () => {
    render(TextField, { label: "Name", value: "Gia" });
    const field = screen.getByLabelText("Name");
    expect(box(field).height).toBe(36);

    await touch(true);
    expect(box(field).height).toBeGreaterThanOrEqual(44);

    await touch(false);
    expect(box(field).height).toBe(36);
  });

  it("RadioGroup options are touch targets without moving the circle", async () => {
    const { container } = render(RadioGroup, {
      legend: "Choice",
      options: [
        { value: "one", label: "One" },
        { value: "two", label: "Two" },
      ],
      value: "one",
    });
    const legend = container.querySelector("legend");
    const rows = [...container.querySelectorAll<HTMLElement>(".row")];
    const labels = [...container.querySelectorAll<HTMLElement>("label")];
    const [firstRadio, secondRadio] =
      screen.getAllByRole<HTMLInputElement>("radio");
    const [firstRow, secondRow] = rows;
    const firstLabel = labels[0];
    if (
      !legend ||
      !firstRow ||
      !secondRow ||
      !firstLabel ||
      !firstRadio ||
      !secondRadio
    )
      throw new Error("Missing radio option");
    const mouse = {
      label: box(firstLabel).height,
      row: box(firstRow).height,
      circleLeft: box(firstRadio).left,
      circleTop: box(firstRadio).top,
    };

    await touch(true);
    expect(box(firstLabel).height).toBeGreaterThanOrEqual(44);
    expect(box(firstRow).height).toBeGreaterThanOrEqual(44);
    expect(box(firstRadio).left).toBeCloseTo(box(legend).left, 0.5);
    const range = document.createRange();
    range.selectNodeContents(firstLabel);
    const line = Array.from(range.getClientRects()).find((r) => r.width > 0);
    if (!line) throw new Error("No line of words");
    const circle = box(firstRadio);
    expect(
      Math.abs((circle.top + circle.bottom - (line.top + line.bottom)) / 2),
    ).toBeLessThanOrEqual(1.5);
    expect(box(firstRow).bottom).toBeLessThanOrEqual(box(secondRow).top);

    await finger("touchStart", [point(secondRow, 0.98, 0.95)]);
    await finger("touchEnd", []);
    await expect.poll(() => secondRadio.checked).toBe(true);

    await touch(false);
    expect(box(firstLabel).height).toBe(mouse.label);
    expect(box(firstRow).height).toBe(mouse.row);
    expect(box(firstRadio).left).toBeCloseTo(mouse.circleLeft, 0.5);
    expect(box(firstRadio).top).toBeCloseTo(mouse.circleTop, 0.5);
  });

  it("RadioGroup chips are touch targets and keep their mouse height", async () => {
    const { container } = render(RadioGroup, {
      legend: "Filter",
      variant: "chips",
      options: [
        { value: "one", label: "All" },
        { value: "two", label: "Mine" },
      ],
      value: "one",
    });
    const chips = [...container.querySelectorAll<HTMLElement>("label")];
    if (!chips[0]) throw new Error("No chip");
    const mouse = box(chips[0]).height;
    expect(mouse).toBeLessThan(44);

    await touch(true);
    for (const chip of chips)
      expect(box(chip).height).toBeGreaterThanOrEqual(44);

    await touch(false);
    expect(box(chips[0]).height).toBe(mouse);
  });
});
