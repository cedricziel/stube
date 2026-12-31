import { render, screen } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import "../../../tokens/dist/tokens.css";
import RadioGroup from "../../src/RadioGroup.svelte";
import { largeText } from "../large-text.ts";

afterEach(() => {
  document.documentElement.style.removeProperty("--text-scale");
});

it("the_circle_is_beside_the_first_line_of_its_label", () => {
  const { container } = render(RadioGroup, {
    legend: "Repeat",
    options: [
      { value: "all", label: "Every appointment in this series, also past" },
      { value: "one", label: "Only this one" },
    ],
    value: "all",
  });
  container.style.width = "240px";
  const circle = screen.getAllByRole("radio")[0];
  const label = container.querySelector("label");
  if (!circle || !label) throw new Error("No choice");
  const text = document.createRange();
  text.selectNodeContents(label);
  const away = () => {
    const box = circle.getBoundingClientRect();
    const line = Array.from(text.getClientRects()).find((r) => r.width > 0);
    return (box.top + box.bottom - (line?.top ?? 0) - (line?.bottom ?? 0)) / 2;
  };
  expect(Math.abs(away())).toBeLessThanOrEqual(1);
  expect(circle.getBoundingClientRect().top).toBe(
    circle.parentElement?.getBoundingClientRect().top,
  );
  for (const scale of [1.3, 2]) {
    largeText(scale);
    expect(Math.abs(away()), String(scale)).toBeLessThanOrEqual(1.5);
  }
});
