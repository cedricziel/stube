import { screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem } from "./fixtures.ts";

const GB = 1e9;

interface Level {
  used_bytes: number;
  reserved_bytes: number;
  limit_bytes: number | null;
}

const level = (used: number, limit: number | null, reserved = 0): Level => ({
  used_bytes: used * GB,
  reserved_bytes: reserved * GB,
  limit_bytes: limit === null ? null : limit * GB,
});

function open(account: Level, household: Level | null = null) {
  return openSettings({
    route: "/storage",
    api: { "GET /api/v1/storage/usage": json({ account, household }) },
  });
}

const meter = () => screen.getByRole("progressbar");

describe("Settings: storage", () => {
  it("meter_shows_used_of_quota", async () => {
    const { el } = open(level(12, 50, 0.5));

    expect(await screen.findByText("12 GB of 50 GB used")).toBeTruthy();
    expect(meter().getAttribute("aria-valuenow")).toBe("24");
    expect(meter().getAttribute("aria-label")).toBe("12 GB of 50 GB used");
    expect(
      screen.getByText("500 MB is reserved for uploads in progress."),
    ).toBeTruthy();
    expect(screen.queryByText(/nearly full|is full/i)).toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("warns_in_words_when_nearly_full", async () => {
    open(level(44, 50, 2));

    expect(
      await screen.findByText("Your storage is nearly full."),
    ).toBeTruthy();
    expect(
      screen.getByText(/A file larger than 4 GB is refused\./),
    ).toBeTruthy();
  });

  it("says_new_uploads_stop_when_full", async () => {
    // Uploads in progress take the rest of the room.
    open(level(49, 50, 1));

    expect(await screen.findByText("Your storage is full.")).toBeTruthy();
    expect(screen.getByText(/New uploads are refused/)).toBeTruthy();
    expect(screen.getByText(/in the trash still count/)).toBeTruthy();
  });

  it("no_limit_without_quota", async () => {
    open(level(3.5, null));

    expect(await screen.findByText("3.5 GB used")).toBeTruthy();
    expect(screen.getByText("No limit set for your account.")).toBeTruthy();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("member_sees_no_household_totals", async () => {
    const { el } = open(level(12, 50));

    await screen.findByText("12 GB of 50 GB used");
    // The navigation names Households; the section itself must not.
    expect(el.querySelector(".content")?.textContent).not.toMatch(/household/i);
  });

  it("shows_household_totals_when_sent", async () => {
    open(level(12, 50), level(300, null, 5));

    expect(await screen.findByText("Household used")).toBeTruthy();
    expect(screen.getByText("300 GB")).toBeTruthy();
    expect(screen.getByText("No limit")).toBeTruthy();
  });

  it("problem_title_on_failure", async () => {
    openSettings({
      route: "/storage",
      api: {
        "GET /api/v1/storage/usage": problem(
          429,
          "urn:stube:problem:rate-limited",
          "Too many requests",
        ),
      },
    });

    expect(await screen.findByText("Too many requests")).toBeTruthy();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });
});
