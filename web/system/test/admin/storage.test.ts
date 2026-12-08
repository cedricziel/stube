import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { axeViolations } from "../axe.ts";
import {
  json,
  members,
  openAdmin,
  problem,
  quotas,
  storage,
} from "./fixtures.ts";

const [, , ada] = members.items.map((m) => m.id) as [string, string, string];
const api = storage;
const adaPath = `PUT /api/v1/storage/quotas/accounts/${encodeURIComponent(ada)}`;
const adaDelete = adaPath.replace(/^PUT/, "DELETE");

const row = async (name: string) => {
  const tr = (await screen.findByText(name)).closest("tr");
  if (!tr) throw new Error(`no row for ${name}`);
  return within(tr);
};

/** The quota buttons follow row order, so their labels show the current sort. */
const order = (): string[] =>
  screen
    .getAllByRole("button", { name: /^Change quota of / })
    .map(
      (button) =>
        button.getAttribute("aria-label")?.replace("Change quota of ", "") ??
        "",
    );

async function editAda() {
  const user = userEvent.setup();
  await user.click(
    (await row("Ada Lovelace")).getByRole("button", {
      name: "Change quota of Ada Lovelace",
    }),
  );
  const dialog = within(screen.getByRole("dialog"));
  return {
    user,
    dialog,
    field: dialog.getByRole("textbox", { name: "Quota in GB" }),
  };
}

describe("Admin: storage", () => {
  it("shows household totals and a table summary", async () => {
    openAdmin({ route: "/storage", api });
    expect(await screen.findByText("Household used")).toBeTruthy();
    expect(screen.getByText("300 GB")).toBeTruthy();
    expect(screen.getByText("Reserved for uploads")).toBeTruthy();
    expect(screen.getByText("5 GB")).toBeTruthy();
    expect(screen.getByText("Household quota")).toBeTruthy();
    expect(screen.getAllByText("1 TB").length).toBeGreaterThan(0);

    const scope = screen.getByRole("rowheader", {
      name: "Total of 3 loaded accounts",
    });
    const summaryRow = scope.closest("tr");
    if (!summaryRow) throw new Error("summary has no row");
    expect(within(summaryRow).getByText("265.5 GB")).toBeTruthy();
    expect(within(summaryRow).getByText("500 MB")).toBeTruthy();
  });

  it("quota_shown_next_to_usage", async () => {
    openAdmin({ route: "/storage", api });
    const adaRow = await row("Ada Lovelace");
    expect(adaRow.getByText("12 GB")).toBeTruthy();
    expect(adaRow.getByText("50 GB")).toBeTruthy();
    expect(adaRow.getByText("500 MB")).toBeTruthy();
    expect(
      adaRow
        .getByRole("progressbar", { name: "Storage of Ada Lovelace" })
        .getAttribute("aria-valuenow"),
    ).toBe("24");
    const own = await row("Test User");
    expect(own.getByText("3.5 GB")).toBeTruthy();
    expect(own.getByText("No limit")).toBeTruthy();
    expect(own.queryByRole("progressbar")).toBeNull();
    const graceRow = await row("Grace Hopper");
    expect(graceRow.getByText("250 GB")).toBeTruthy();
    expect(graceRow.getByText("1 TB")).toBeTruthy();
  });

  it("sorts by column and back", async () => {
    const user = userEvent.setup();
    openAdmin({ route: "/storage", api });
    await row("Ada Lovelace");
    expect(order()).toEqual(["Ada Lovelace", "Grace Hopper", "Test User"]);
    expect(
      screen
        .getByRole("columnheader", { name: "Account" })
        .getAttribute("aria-sort"),
    ).toBe("ascending");

    await user.click(screen.getByRole("button", { name: "Used" }));
    expect(order()).toEqual(["Test User", "Ada Lovelace", "Grace Hopper"]);
    expect(
      screen
        .getByRole("columnheader", { name: "Used" })
        .getAttribute("aria-sort"),
    ).toBe("ascending");

    await user.click(screen.getByRole("button", { name: "Used" }));
    expect(order()).toEqual(["Grace Hopper", "Ada Lovelace", "Test User"]);
    expect(
      screen
        .getByRole("columnheader", { name: "Used" })
        .getAttribute("aria-sort"),
    ).toBe("descending");
  });

  it("uses the shared table without selection or filters", async () => {
    openAdmin({ route: "/storage", api });
    await row("Ada Lovelace");
    expect(screen.queryByRole("checkbox", { name: "Select row" })).toBeNull();
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(screen.getByRole("columnheader", { name: "Manage" })).toBeTruthy();
  });

  it("setting_quota_puts_limit_bytes", async () => {
    const bodies: unknown[] = [];
    const { ctx } = openAdmin({
      route: "/storage",
      api: {
        ...api,
        [adaPath]: async (r: Request) => {
          bodies.push(await r.json());
          return json({ account_id: ada, limit_bytes: 20_000_000_000 });
        },
      },
    });
    const { user, dialog, field } = await editAda();
    expect((field as HTMLInputElement).value).toBe("50");
    await user.clear(field);
    await user.type(field, "20");
    await user.click(dialog.getByRole("button", { name: "Save" }));
    const adaRow = await row("Ada Lovelace");
    expect(await adaRow.findByText("20 GB")).toBeTruthy();
    expect(
      adaRow
        .getByRole("progressbar", { name: "Storage of Ada Lovelace" })
        .getAttribute("aria-valuenow"),
    ).toBe("60");
    expect(bodies).toEqual([{ limit_bytes: 20_000_000_000 }]);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Ada Lovelace's quota is now 20 GB.",
    ]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("removing_the_limit_deletes_the_quota", async () => {
    const { ctx } = openAdmin({
      route: "/storage",
      api: { ...api, [adaDelete]: json(undefined, 204) },
    });
    const { user, dialog } = await editAda();
    await user.click(dialog.getByRole("button", { name: "Remove limit" }));
    const adaRow = await row("Ada Lovelace");
    expect(await adaRow.findByText("No limit")).toBeTruthy();
    expect(adaRow.queryByRole("progressbar")).toBeNull();
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Ada Lovelace has no storage limit now.",
    ]);
  });

  // "1,000" is a thousand in English, not one; a tiny value would round to a 0-byte quota.
  it.each(["lots", "1,000", "0.0000000001", "1e12", "-5"])(
    "invalid_quota_is_not_sent: %s",
    async (entry) => {
      const { ctx } = openAdmin({ route: "/storage", api });
      const { user, dialog, field } = await editAda();
      await user.clear(field);
      await user.type(field, entry);
      await user.click(dialog.getByRole("button", { name: "Save" }));
      expect(
        dialog.getByText("Enter a number of gigabytes, such as 50 or 2.5."),
      ).toBeTruthy();
      expect(ctx.calls.api.filter((c) => c.startsWith("PUT"))).toEqual([]);
    },
  );

  it("member_without_quota_row_can_get_one", async () => {
    openAdmin({
      route: "/storage",
      api: {
        ...api,
        "GET /api/v1/storage/quotas": { items: quotas.items.slice(0, 2) },
      },
    });
    const adaRow = await row("Ada Lovelace");
    expect(adaRow.getByText("—")).toBeTruthy();
    expect(adaRow.getByText("No limit")).toBeTruthy();
    expect(
      adaRow.getByRole("button", { name: "Change quota of Ada Lovelace" }),
    ).toBeTruthy();
  });

  it("refusal_after_closing_shows_on_page", async () => {
    let refuse: (r: Response) => void = () => undefined;
    openAdmin({
      route: "/storage",
      api: {
        ...api,
        [adaPath]: () =>
          new Promise<Response>((resolve) => {
            refuse = resolve;
          }),
      },
    });
    const { user, dialog, field } = await editAda();
    await user.clear(field);
    await user.type(field, "20");
    await user.click(dialog.getByRole("button", { name: "Save" }));
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    refuse(problem(503, "urn:stube:problem:unavailable", "Storage is busy"));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Storage is busy",
    );
    const adaRow = await row("Ada Lovelace");
    expect(adaRow.getByText("50 GB")).toBeTruthy();
  });

  it("refused_quota_keeps_dialog_with_problem", async () => {
    openAdmin({
      route: "/storage",
      api: {
        ...api,
        [adaPath]: problem(404, "urn:stube:problem:not-found", "Not found", {
          detail: "Ada is no longer a member of this household",
        }),
      },
    });
    const { user, dialog, field } = await editAda();
    await user.clear(field);
    await user.type(field, "20");
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Ada is no longer a member of this household",
    );
    const adaRow = await row("Ada Lovelace");
    expect(adaRow.getByText("50 GB")).toBeTruthy();
  });

  it("load_failure_shows_problem_title", async () => {
    openAdmin({
      route: "/storage",
      api: {
        ...api,
        "GET /api/v1/storage/quotas": problem(
          403,
          "urn:stube:problem:forbidden",
          "You may not manage this household",
        ),
      },
    });
    expect(
      await screen.findByText("You may not manage this household"),
    ).toBeTruthy();
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({ route: "/storage", api });
    await row("Ada Lovelace");
    expect(await axeViolations(el)).toEqual([]);
  });
});
