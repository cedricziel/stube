import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { EmptyState, ProgressBar, Spinner } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import { text } from "./snippet.ts";

describe("ProgressBar", () => {
  it("keyboard_and_roles", async () => {
    const { rerender } = render(ProgressBar, {
      label: "Uploading",
      value: 0.25,
    });
    const bar = screen.getByRole("progressbar", { name: "Uploading" });
    expect(bar.getAttribute("aria-valuenow")).toBe("25");
    expect(bar.getAttribute("aria-valuemin")).toBe("0");
    expect(bar.getAttribute("aria-valuemax")).toBe("100");

    await rerender({ value: undefined });
    expect(bar.hasAttribute("aria-valuenow")).toBe(false);
  });

  it("unknown_value_is_indeterminate", () => {
    render(ProgressBar, { label: "Uploading", value: 0 / 0 });
    expect(screen.getByRole("progressbar").hasAttribute("aria-valuenow")).toBe(
      false,
    );
  });

  it("clamps_value", () => {
    render(ProgressBar, { label: "Uploading", value: 3 });
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe(
      "100",
    );
  });

  it("axe_clean", async () => {
    const { container } = render(ProgressBar, {
      label: "Uploading",
      value: 0.5,
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});

describe("Spinner", () => {
  it("keyboard_and_roles", () => {
    render(Spinner, { label: "Loading photos" });
    // Not a live region: the view announces what finished loading.
    expect(
      screen.getByRole("progressbar", { name: "Loading photos" }),
    ).toBeTruthy();
  });

  it("axe_clean", async () => {
    const { container } = render(Spinner, {});
    expect(screen.getByRole("progressbar", { name: "Loading" })).toBeTruthy();
    expect(await axeViolations(container)).toEqual([]);
  });
});

describe("EmptyState", () => {
  it("keyboard_and_roles", () => {
    render(EmptyState, {
      icon: "photos",
      title: "No photos yet",
      description: "Upload some to get started.",
      actions: text("Upload"),
    });
    expect(screen.getByRole("heading", { name: "No photos yet" })).toBeTruthy();
    expect(screen.getByText("Upload some to get started.")).toBeTruthy();
    expect(screen.getByText("Upload")).toBeTruthy();
  });

  it("axe_clean", async () => {
    const { container } = render(EmptyState, {
      icon: "files",
      title: "Empty folder",
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});
