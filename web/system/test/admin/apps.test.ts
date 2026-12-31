import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const files = {
  id: "files",
  name: "Files",
  version: "0.1.0",
  enabled: true,
  protocols: ["webdav"],
  surface: { nav: { name: "Files", icon: "files" } },
};
const photos = {
  id: "photos",
  name: "Photos",
  version: "0.2.0",
  enabled: true,
  protocols: [],
  surface: { nav: { name: "Photos", icon: "photos" } },
  content_reads: ["files/file"],
};
const music = {
  id: "music",
  name: "Music",
  version: "0.1.0",
  enabled: true,
  protocols: [],
  surface: { nav: { name: "Music", icon: "music" } },
};
/** A disabled module comes without a surface; `name` still names it. */
const notes = {
  id: "notes",
  name: "Notes",
  version: "0.1.0",
  enabled: false,
  protocols: [],
};
const modules = { items: [files, photos, notes] };

const row = async (name: string) => {
  const li = (await screen.findByRole("switch", { name })).closest("li");
  if (!li) throw new Error(`no row for ${name}`);
  return within(li);
};

describe("Admin: apps", () => {
  it("keeps_enabled_modules_visible_without_a_web_bundle", async () => {
    openAdmin({
      route: "/apps",
      api: {
        "GET /api/v1/household/modules": { items: [music] },
      },
    });
    expect(
      (await screen.findByRole("switch", { name: "Music" })).ariaChecked,
    ).toBe("true");
  });

  it("shows_content_reads_of_photos", async () => {
    openAdmin({
      route: "/apps",
      api: { "GET /api/v1/household/modules": modules },
    });
    await row("Photos");
    expect(
      screen.getByRole("switch", {
        name: "Photos",
        description: "Can read: Files",
      }),
    ).toBeTruthy();
    expect(screen.getByRole("switch", { name: "Photos" }).ariaChecked).toBe(
      "true",
    );
    expect(screen.getByRole("switch", { name: "Notes" }).ariaChecked).toBe(
      "false",
    );
  });

  it("no_content_line_when_empty", async () => {
    openAdmin({
      route: "/apps",
      api: { "GET /api/v1/household/modules": modules },
    });
    expect((await row("Files")).queryByText(/Can read/)).toBeNull();
  });

  it("turning_on_takes_the_name_from_the_answer", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/apps",
      api: {
        "GET /api/v1/household/modules": modules,
        "PUT /api/v1/household/modules/notes": json({
          ...notes,
          enabled: true,
          surface: { nav: { name: "Notes", icon: "notes" } },
        }),
      },
    });
    await user.click(await screen.findByRole("switch", { name: "Notes" }));
    await screen.findByRole("switch", { name: "Notes" });
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Notes is on. Members' docks update when they next load Stube.",
    ]);
  });

  it("names_a_switched_off_app_properly", async () => {
    openAdmin({
      route: "/apps",
      session: { role: "owner" },
      api: { "GET /api/v1/household/modules": { items: [notes] } },
    });
    expect(await screen.findByRole("switch", { name: "Notes" })).toBeTruthy();
    // Quiet on the page; the filled red is for the question that follows.
    const remove = screen.getByRole("button", { name: "Delete data of Notes" });
    expect(remove.classList).toContain("danger-outline");
  });

  it("leaves_out_a_switched_off_module_without_anything_to_use", async () => {
    // No navigation entry means no name, and it serves no protocol either.
    const unfinished = { ...notes, id: "unfinished", name: undefined };
    const sync = { ...unfinished, id: "sync", protocols: ["webdav"] };
    const running = { ...unfinished, id: "running", enabled: true };
    openAdmin({
      route: "/apps",
      session: { role: "owner" },
      api: {
        "GET /api/v1/household/modules": {
          items: [files, unfinished, sync, running],
        },
      },
    });
    await row("Files");
    expect(screen.queryByRole("switch", { name: "unfinished" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Delete data of unfinished" }),
    ).toBeNull();
    expect(screen.getByRole("switch", { name: "sync" })).toBeTruthy();
    expect(screen.getByRole("switch", { name: "running" })).toBeTruthy();
  });

  it("turning_off_puts_enabled_false", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const { ctx } = openAdmin({
      route: "/apps",
      api: {
        "GET /api/v1/household/modules": modules,
        "PUT /api/v1/household/modules/photos": async (r: Request) => {
          bodies.push(await r.json());
          return json({ ...photos, enabled: false, surface: undefined });
        },
      },
    });
    const toggle = await screen.findByRole("switch", { name: "Photos" });
    await user.click(toggle);
    await vi.waitFor(() => {
      expect(ctx.calls.toast).toHaveLength(1);
    });
    expect(bodies).toEqual([{ enabled: false }]);
    expect(toggle.ariaChecked).toBe("false");
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Photos is off. Members' docks update when they next load Stube.",
    ]);
  });

  it("refused_toggle_shows_problem_and_restores", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/apps",
      api: {
        "GET /api/v1/household/modules": modules,
        "PUT /api/v1/household/modules/notes": problem(
          409,
          "urn:stube:problem:conflict",
          "Conflict",
          {
            detail: "Its data is still being deleted",
          },
        ),
      },
    });
    const toggle = await screen.findByRole("switch", { name: "Notes" });
    await user.click(toggle);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Its data is still being deleted",
    );
    expect(toggle.ariaChecked).toBe("false");
  });

  it("purge_sent_only_after_typed_name", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/apps",
      session: { role: "owner" },
      api: {
        "GET /api/v1/household/modules": modules,
        "PUT /api/v1/household/modules/photos": json({
          ...photos,
          enabled: false,
        }),
        "DELETE /api/v1/household/modules/photos/data": json(
          { job: "stube:core:job:1" },
          202,
        ),
      },
    });
    const photosRow = await row("Photos");
    // Data can be deleted only while the app is off.
    expect(photosRow.queryByRole("button", { name: /Delete/ })).toBeNull();
    const toggle = screen.getByRole("switch", { name: "Photos" });
    await user.click(toggle);
    await vi.waitFor(() => {
      expect(toggle.hasAttribute("disabled")).toBe(false);
    });
    await user.click(
      photosRow.getByRole("button", { name: "Delete data of Photos" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const confirm = dialog.getByRole("button", { name: "Delete data" });
    expect(confirm.hasAttribute("disabled")).toBe(true);
    const field = dialog.getByRole("textbox", {
      name: "Type Photos to confirm",
    });
    await user.type(field, "photos");
    expect(confirm.hasAttribute("disabled")).toBe(true);
    await user.clear(field);
    await user.type(field, "Photos");
    expect(ctx.calls.api).not.toContain(
      "DELETE /api/v1/household/modules/photos/data",
    );
    await user.click(confirm);
    expect(ctx.calls.api).toContain(
      "DELETE /api/v1/household/modules/photos/data",
    );
    expect(ctx.calls.toast.map((t) => t.message)).toContain(
      "Deleting the data of Photos.",
    );
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("admin_cannot_purge", async () => {
    openAdmin({
      route: "/apps",
      api: { "GET /api/v1/household/modules": modules },
    });
    expect(
      (await row("Notes")).queryByRole("button", { name: /Delete/ }),
    ).toBeNull();
  });

  it("refused_purge_keeps_dialog_with_problem", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/apps",
      session: { role: "owner" },
      api: {
        "GET /api/v1/household/modules": modules,
        "DELETE /api/v1/household/modules/notes/data": problem(
          409,
          "urn:stube:problem:conflict",
          "Conflict",
          {
            detail: "Turn the app off first",
          },
        ),
      },
    });
    await user.click(
      (await row("Notes")).getByRole("button", {
        name: "Delete data of Notes",
      }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(
      dialog.getByRole("textbox", { name: "Type Notes to confirm" }),
      "Notes",
    );
    await user.click(dialog.getByRole("button", { name: "Delete data" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Turn the app off first",
    );
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({
      route: "/apps",
      session: { role: "owner" },
      api: { "GET /api/v1/household/modules": modules },
    });
    await row("Photos");
    expect(await axeViolations(el)).toEqual([]);
  });
});
