import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem } from "./fixtures.ts";

afterEach(() => {
  vi.useRealTimers();
});

async function confirmDelete(user: ReturnType<typeof userEvent.setup>) {
  await user.click(
    await screen.findByRole("button", { name: "Delete account" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  await user.type(
    dialog.getByRole("textbox", { name: "Type ada to confirm" }),
    "ada",
  );
  await user.click(dialog.getByRole("button", { name: "Delete account" }));
  return dialog;
}

describe("Settings: my data", () => {
  it("exports_own_data_and_gets_link", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const bodies: unknown[] = [];
    openSettings({
      route: "/data",
      api: {
        "POST /api/v1/exports": async (r: Request) => {
          bodies.push(await r.json());
          return json({ id: "e7", status: "running" }, 202);
        },
        "GET /api/v1/exports/e7": json({
          id: "e7",
          status: "complete",
          download: "/api/v1/blobs/e7hash?via=stube:core:export:e7",
        }),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Export my data" }),
    );
    await vi.advanceTimersByTimeAsync(3000);
    const link = await screen.findByRole("link", {
      name: "Download the export",
    });
    expect(link.getAttribute("href")).toBe(
      "/api/v1/blobs/e7hash?via=stube:core:export:e7",
    );
    expect(link.getAttribute("download")).toBe("stube-export.zip");
    expect(bodies).toEqual([{ scope: "account" }]);
  });

  it("the_page_and_the_question_say_what_the_export_leaves_out", async () => {
    const user = userEvent.setup();
    const { el } = openSettings({ route: "/data" });
    const missing =
      "The export does not contain files, notes, photos or music.";
    await screen.findByRole("button", { name: "Export my data" });
    expect(el.textContent).toContain(missing);
    expect(el.textContent).toContain("To save those, open Files");
    await user.click(
      await screen.findByRole("button", { name: "Delete account" }),
    );
    expect(screen.getByRole("dialog").textContent).toContain(missing);
  });

  it("delete_sent_only_after_typed_username", async () => {
    const user = userEvent.setup();
    const { ctx } = openSettings({
      route: "/data",
      api: { "DELETE /api/v1/me": json(undefined, 204) },
    });
    await user.click(
      await screen.findByRole("button", { name: "Delete account" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    expect(
      dialog.getByText(
        "Your private calendar, contacts and task list, and any others that only you can see, are deleted at once, in every household. Those that you share stay for the people who can see them.",
      ),
    ).toBeTruthy();
    const confirm = dialog.getByRole("button", { name: "Delete account" });
    await user.type(
      dialog.getByRole("textbox", { name: "Type ada to confirm" }),
      "Ada",
    );
    expect(confirm.hasAttribute("disabled")).toBe(true);
    expect(ctx.calls.api).not.toContain("DELETE /api/v1/me");
  });

  it("deleted_account_says_so_and_links_to_sign_in", async () => {
    const user = userEvent.setup();
    const { ctx } = openSettings({
      route: "/data",
      api: { "DELETE /api/v1/me": json(undefined, 204) },
    });
    await confirmDelete(user);
    expect(await screen.findByText("Your account was deleted.")).toBeTruthy();
    expect(
      screen.getByRole("link", { name: "Go to sign-in" }).getAttribute("href"),
    ).toBe("/");
    expect(ctx.calls.api).toContain("DELETE /api/v1/me");
  });

  it("last_owner_refusal_stays_in_dialog", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/data",
      api: {
        "DELETE /api/v1/me": problem(
          409,
          "urn:stube:problem:conflict",
          "Conflict",
          { detail: "You are the only owner of Lovelace" },
        ),
      },
    });
    const dialog = await confirmDelete(user);
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "You are the only owner of Lovelace",
    );
  });

  it("delete_retry_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openSettings({
      route: "/data",
      api: {
        "DELETE /api/v1/me": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          if (keys.length === 1) throw new TypeError("Failed to fetch");
          return json(undefined, 204);
        },
      },
    });
    const dialog = await confirmDelete(user);
    await dialog.findByRole("alert");
    await user.click(dialog.getByRole("button", { name: "Delete account" }));
    await screen.findByText("Your account was deleted.");
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
  });

  it("axe_clean", async () => {
    const { el } = openSettings({ route: "/data" });
    await screen.findByRole("button", { name: "Delete account" });
    expect(await axeViolations(el)).toEqual([]);
  });
});
