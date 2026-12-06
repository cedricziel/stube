import { ProblemError } from "@stube/sdk";
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ProblemView } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const problem = (type: string, status: number, detail?: string) =>
  new ProblemError(
    { type: `urn:stube:problem:${type}`, title: `Title ${type}`, detail },
    new Response(null, { status }),
  );

describe("ProblemView", () => {
  it("shows_title_and_detail", () => {
    render(ProblemView, {
      problem: problem("forbidden", 403, "Ask an admin for access."),
    });
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("Title forbidden");
    expect(alert.textContent).toContain("Ask an admin for access.");
  });

  it("chooses_actions_by_type_not_status", async () => {
    const user = userEvent.setup();
    const onretry = vi.fn();
    const onsignin = vi.fn();
    // A 500 that says forbidden: retrying cannot help.
    const { unmount } = render(ProblemView, {
      problem: problem("forbidden", 500),
      onretry,
      onsignin,
    });
    expect(screen.queryAllByRole("button")).toEqual([]);
    unmount();

    // A 403 that says rate-limited: trying again later can.
    const second = render(ProblemView, {
      problem: problem("rate-limited", 403),
      onretry,
      onsignin,
    });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(onretry).toHaveBeenCalledOnce();
    second.unmount();

    render(ProblemView, {
      problem: problem("unauthenticated", 400),
      onretry,
      onsignin,
    });
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    expect(onsignin).toHaveBeenCalledOnce();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("offers_no_action_without_its_handler", () => {
    render(ProblemView, { problem: problem("internal", 500) });
    expect(screen.queryAllByRole("button")).toEqual([]);
  });

  it("axe_clean", async () => {
    const { container } = render(ProblemView, {
      problem: problem("conflict", 409, "Someone else changed it."),
      onretry: () => undefined,
    });
    expect(screen.getByRole("button", { name: "Reload" })).toBeTruthy();
    expect(await axeViolations(container)).toEqual([]);
  });
});
