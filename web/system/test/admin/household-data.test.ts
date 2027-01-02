import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { loadAdminTexts } from "../../src/texts/admin/index.ts";
import { loadTexts } from "../../src/texts/index.ts";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const household = { id: "stube:core:household:h", name: "Lovelace" };
const api = { "GET /api/v1/household": household };
const owner = { session: { role: "owner" }, route: "/data" } as const;

afterEach(() => {
  vi.useRealTimers();
});

describe("Admin: household data", () => {
  it("owner_exports_household_and_gets_link", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const bodies: unknown[] = [];
    const states = [
      { id: "e1", status: "running" },
      {
        id: "e1",
        status: "complete",
        download: "/api/v1/blobs/e1hash?via=stube:core:export:e1",
      },
    ];
    openAdmin({
      ...owner,
      api: {
        ...api,
        "POST /api/v1/exports": async (r: Request) => {
          bodies.push(await r.json());
          return json({ id: "e1", status: "pending" }, 202);
        },
        "GET /api/v1/exports/e1": () => json(states.shift() ?? states[1]),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Export household" }),
    );
    expect(await screen.findByText("Preparing the export…")).toBeTruthy();
    await vi.advanceTimersByTimeAsync(5000);
    const link = await screen.findByRole("link", {
      name: "Download the export",
    });
    expect(link.getAttribute("href")).toBe(
      "/api/v1/blobs/e1hash?via=stube:core:export:e1",
    );
    expect(link.getAttribute("download")).toBe("stube-export.zip");
    expect(bodies).toEqual([{ scope: "household" }]);
  });

  it.each([
    [
      "en",
      "Export household",
      /does not contain files, notes, photos, music or tables/,
      /Every member must save their own files: open Files/,
      /everything the household stored/,
    ],
    [
      "de",
      "Haushalt exportieren",
      /enthält keine Dateien, Notizen, Fotos, Musik oder Tabellen/,
      /Jedes Mitglied muss die eigenen Dateien selbst sichern: Öffne/,
      /mit allem, was der Haushalt gespeichert hat/,
    ],
    [
      "de-x-formal",
      "Haushalt exportieren",
      /enthält keine Dateien, Notizen, Fotos, Musik oder Tabellen/,
      /Jedes Mitglied muss die eigenen Dateien selbst sichern: Öffnen Sie/,
      /mit allem, was der Haushalt gespeichert hat/,
    ],
  ])(
    "the_page_says_what_the_export_leaves_out (%s)",
    async (locale, button, missing, instead, never) => {
      const opened = openAdmin({
        ...owner,
        session: { ...owner.session, locale },
        api,
      });
      const handle = await opened.handle;
      try {
        await screen.findByRole("button", { name: button });
        expect(opened.el.textContent).toMatch(missing);
        expect(opened.el.textContent).toMatch(instead);
        expect(opened.el.textContent).not.toMatch(never);
      } finally {
        await handle.unmount();
        await loadTexts("en");
        await loadAdminTexts("en");
      }
    },
  );

  it("export_retry_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openAdmin({
      ...owner,
      api: {
        ...api,
        "POST /api/v1/exports": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          if (keys.length === 1) throw new TypeError("Failed to fetch");
          return json({ id: "e1", status: "failed" }, 202);
        },
      },
    });
    const exportButton = await screen.findByRole("button", {
      name: "Export household",
    });
    await user.click(exportButton);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Stube could not be reached",
    );
    await user.click(exportButton);
    expect(
      await screen.findByText("The export failed. Try again later."),
    ).toBeTruthy();
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
  });

  it("admin_has_no_household_data_section", async () => {
    openAdmin({
      route: "/data",
      api: { ...api, "GET /api/v1/household/members": { items: [] } },
    });
    expect(
      await screen.findByRole("textbox", { name: "Household name" }),
    ).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Household data" })).toBeNull();
  });

  it("export_key_kept_until_export_ends", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const keys: (string | null)[] = [];
    openAdmin({
      ...owner,
      api: {
        ...api,
        "POST /api/v1/exports": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          return json({ id: "e1", status: "pending" }, 202);
        },
        "GET /api/v1/exports/e1": () => {
          throw new TypeError("Failed to fetch");
        },
      },
    });
    const exportButton = await screen.findByRole("button", {
      name: "Export household",
    });
    await user.click(exportButton);
    await vi.advanceTimersByTimeAsync(3000);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Stube could not be reached",
    );
    await user.click(exportButton);
    expect(keys).toHaveLength(2);
    expect(keys[1]).toBe(keys[0]);
  });

  it("delete_retry_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openAdmin({
      ...owner,
      api: {
        ...api,
        "DELETE /api/v1/household": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          if (keys.length === 1) throw new TypeError("Failed to fetch");
          return json(undefined, 204);
        },
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Delete household" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(
      dialog.getByRole("textbox", { name: "Type Lovelace to confirm" }),
      "Lovelace",
    );
    const confirm = dialog.getByRole("button", { name: "Delete household" });
    await user.click(confirm);
    await dialog.findByRole("alert");
    await user.click(confirm);
    await screen.findByText("The household Lovelace was deleted.");
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
  });

  it("delete_sent_only_after_typed_name", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      ...owner,
      api: { ...api, "DELETE /api/v1/household": json(undefined, 204) },
    });
    await user.click(
      await screen.findByRole("button", { name: "Delete household" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const confirm = dialog.getByRole("button", { name: "Delete household" });
    const field = dialog.getByRole("textbox", {
      name: "Type Lovelace to confirm",
    });
    await user.type(field, "lovelace");
    expect(confirm.hasAttribute("disabled")).toBe(true);
    await user.clear(field);
    await user.type(field, "Lovelace");
    expect(ctx.calls.api).not.toContain("DELETE /api/v1/household");
    await user.click(confirm);
    expect(
      await screen.findByText("The household Lovelace was deleted."),
    ).toBeTruthy();
    expect(
      screen.getByRole("link", { name: "Go to sign-in" }).getAttribute("href"),
    ).toBe("/");
    expect(ctx.calls.api).toContain("DELETE /api/v1/household");
  });

  it.each([
    [
      "en",
      "Delete household",
      [
        /loses access at once/,
        /After 30 days, all data .* deleted for good/,
        /whoever runs the server can bring it back/,
        /Backups and copies on devices are not deleted/,
        /The export does not contain files, notes, photos, music or tables/,
      ],
    ],
    [
      "de",
      "Haushalt löschen",
      [
        /sofort keinen Zugriff/,
        /Nach 30 Tagen werden alle Daten .* endgültig gelöscht/,
        /kann ihn zurückholen, wer den Server betreibt/,
        /Backups und Kopien auf Geräten werden nicht gelöscht/,
        /Der Export enthält keine Dateien, Notizen, Fotos, Musik oder Tabellen/,
      ],
    ],
  ])(
    "the_dialog_says_30_days_and_who_can_undo (%s)",
    async (locale, button, sentences) => {
      const user = userEvent.setup();
      const opened = openAdmin({
        ...owner,
        session: { ...owner.session, locale },
        api,
      });
      const handle = await opened.handle;
      try {
        await user.click(await screen.findByRole("button", { name: button }));
        const dialog = screen.getByRole("dialog");
        for (const sentence of sentences)
          expect(dialog.textContent).toMatch(sentence);
      } finally {
        await handle.unmount();
        await loadTexts("en");
        await loadAdminTexts("en");
      }
    },
  );

  it("refused_delete_keeps_dialog_with_problem", async () => {
    const user = userEvent.setup();
    openAdmin({
      ...owner,
      api: {
        ...api,
        "DELETE /api/v1/household": problem(
          403,
          "urn:stube:problem:forbidden",
          "Forbidden",
          { detail: "Sign in again to delete the household" },
        ),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Delete household" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(
      dialog.getByRole("textbox", { name: "Type Lovelace to confirm" }),
      "Lovelace",
    );
    await user.click(dialog.getByRole("button", { name: "Delete household" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Sign in again to delete the household",
    );
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({ ...owner, api });
    await screen.findByRole("button", { name: "Delete household" });
    expect(await axeViolations(el)).toEqual([]);
  });
});
