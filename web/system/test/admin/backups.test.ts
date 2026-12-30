import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { json, openAdmin, problem } from "./fixtures.ts";

describe("Admin: backups", () => {
  const backups = async (
    backup: unknown,
    instanceAdmin = true,
    last_update: unknown = null,
  ) => {
    const opened = openAdmin({
      route: "/overview",
      api: {
        "GET /api/v1/me": { instance_admin: instanceAdmin },
        "GET /api/v1/system/backup": { backup, last_update },
      },
    });
    await screen.findByRole("heading", {
      level: 2,
      name: instanceAdmin ? "Backups" : "Members",
    });
    return opened;
  };
  const hoursAgo = (hours: number) =>
    new Date(Date.now() - hours * 3_600_000).toISOString();

  it("says_how_old_the_last_good_backup_is", async () => {
    await backups({ last_success_at: hoursAgo(3), last_outcome: "ok" });
    expect(
      await screen.findByText("Last good backup: 3 hours ago"),
    ).toBeTruthy();
    expect(screen.queryByText(/failed|full/)).toBeNull();
  });

  it("a_full_destination_does_not_hide_the_last_good_backup", async () => {
    await backups({ last_success_at: hoursAgo(72), last_outcome: "full" });
    expect(await screen.findByText(/destination is full/)).toBeTruthy();
    expect(screen.getByText("Last good backup: 3 days ago")).toBeTruthy();
  });

  it("a_failure_without_a_success_shows_no_age", async () => {
    await backups({ last_success_at: null, last_outcome: "failed" });
    expect(await screen.findByText("The last attempt failed.")).toBeTruthy();
    expect(screen.queryByText(/Last good backup/)).toBeNull();
  });

  it("says_when_no_backup_is_recorded", async () => {
    await backups(null);
    expect(await screen.findByText("No backup recorded yet")).toBeTruthy();
  });

  it("says_whether_the_last_update_had_a_copy", async () => {
    await backups({ last_success_at: hoursAgo(3), last_outcome: "ok" }, true, {
      at: hoursAgo(72),
      outcome: "copied",
      reason: null,
    });
    expect(
      await screen.findByText(
        "Last update: 3 days ago, with a copy of the database made first.",
      ),
    ).toBeTruthy();
  });

  it("an_update_without_a_copy_says_why", async () => {
    await backups(null, true, {
      at: hoursAgo(5),
      outcome: "without_copy",
      reason: "the backup destination is full",
    });
    expect(
      await screen.findByText(
        "Warning: the last update (5 hours ago) ran without a copy of the database, because it could not be made: the backup destination is full.",
      ),
    ).toBeTruthy();
    expect(screen.getByText(/^Warning: the last update/).className).toContain(
      "error",
    );
  });

  it("an_update_with_no_destination_says_so_without_an_alarm", async () => {
    await backups(null, true, {
      at: hoursAgo(5),
      outcome: "no_destination",
      reason: null,
    });
    const line = await screen.findByText(
      "The last update (5 hours ago) ran without a copy of the database, because no backup destination is set up.",
    );
    expect(line.className).not.toContain("error");
  });

  it("says_when_the_update_ran_without_the_step", async () => {
    await backups(null, true, {
      at: hoursAgo(5),
      outcome: "no_step",
      reason: null,
    });
    const line = await screen.findByText(
      "The last update (5 hours ago) ran without the copy step, so no copy of the database was made first. The backup guide describes how to get one.",
    );
    expect(line.className).not.toContain("error");
  });

  it("says_nothing_of_updates_when_none_is_recorded", async () => {
    await backups(null);
    await screen.findByText("No backup recorded yet");
    expect(screen.queryByText(/Last update/)).toBeNull();
  });

  // Anything under /api/v1/admin/ makes the shell ask for an admin sign-in.
  it("opening_it_asks_for_no_admin_sign_in", async () => {
    const { ctx } = await backups(null);
    await screen.findByText("No backup recorded yet");
    expect(ctx.calls.api).toContain("GET /api/v1/system/backup");
    expect(ctx.calls.api.filter((c) => c.includes("/api/v1/admin/"))).toEqual(
      [],
    );
  });

  it("stopped_backups_can_be_rechecked", async () => {
    const user = userEvent.setup();
    let allowed = true;
    openAdmin({
      api: {
        "GET /api/v1/me": { instance_admin: true },
        "GET /api/v1/system/backup": () =>
          allowed
            ? json({
                backup: { last_success_at: hoursAgo(216), last_outcome: "ok" },
                alert: "stopped",
              })
            : problem(403, "urn:stube:problem:forbidden", "Access denied"),
      },
    });
    expect(await screen.findByText(/Backups have stopped/)).toBeTruthy();
    await user.click(screen.getByText("How to recover"));
    expect(screen.getByText(/empty replacement/)).toBeTruthy();
    expect(screen.getByText(/app passwords/)).toBeTruthy();
    const recheck = vi.fn();
    window.addEventListener("stube:backup-recheck", recheck, { once: true });
    allowed = false;
    await user.click(screen.getByRole("button", { name: "Check again" }));
    expect(recheck).toHaveBeenCalledOnce();
    expect(await screen.findByText("Access denied")).toBeTruthy();
    expect(screen.queryByText(/Last good backup|empty replacement/)).toBeNull();
  });

  it("only_instance_admins_hear_about_backups", async () => {
    await backups(null, false);
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByText("Backups")).toBeNull();
    expect(screen.queryByRole("link", { name: "Backups" })).toBeNull();
  });
});
