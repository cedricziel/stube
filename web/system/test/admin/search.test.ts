import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const discovery = {
  search: { full_text: true, languages: ["english", "german"] },
};
const api = {
  "GET /api/v1/search/settings": { language: "english" },
  "GET /.well-known/stube": discovery,
};

const language = () =>
  screen.findByRole("combobox", { name: "Search language" });
const optionLabels = () =>
  screen.getAllByRole("option").map((o) => o.textContent.trim());

afterEach(() => {
  vi.useRealTimers();
});

describe("Admin: search", () => {
  it("languages_come_from_discovery", async () => {
    const user = userEvent.setup();
    openAdmin({ route: "/search", api });
    await user.click(await language());
    expect(optionLabels()).toEqual([
      "Automatic (German, English)",
      "English",
      "German",
    ]);
  });

  it("current_language_kept_without_discovery_list", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/search",
      api: { ...api, "GET /.well-known/stube": {} },
    });
    await user.click(await language());
    expect(optionLabels()).toEqual(["Automatic (German, English)", "English"]);
  });

  it("language_change_puts_language", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const { ctx } = openAdmin({
      route: "/search",
      api: {
        ...api,
        "PUT /api/v1/search/settings": async (r: Request) => {
          bodies.push(await r.json());
          return json({ language: "german" });
        },
      },
    });
    await user.click(await language());
    await user.click(screen.getByRole("option", { name: "German" }));
    await vi.waitFor(() => {
      expect(ctx.calls.toast).toHaveLength(1);
    });
    expect(bodies).toEqual([{ language: "german" }]);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Search uses German now. The search index is being rebuilt.",
    ]);
  });

  it("refused_language_shows_problem_and_restores", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/search",
      api: {
        ...api,
        "PUT /api/v1/search/settings": problem(
          400,
          "urn:stube:problem:search:unsupported-language",
          "This language is not supported",
        ),
      },
    });
    const select = await language();
    await user.click(select);
    await user.click(screen.getByRole("option", { name: "German" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "This language is not supported",
    );
    expect(select.textContent).toContain("English");
  });

  it("reindex_in_progress_problem_shown", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/search",
      api: {
        ...api,
        "POST /api/v1/search/reindex": problem(
          409,
          "urn:stube:problem:search:reindex-in-progress",
          "The search index is already being rebuilt",
        ),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Rebuild search index" }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "The search index is already being rebuilt",
    );
  });

  it("reindex_reports_completion", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const states = ["running", "completed"];
    openAdmin({
      route: "/search",
      api: {
        ...api,
        "POST /api/v1/search/reindex": json(
          { id: "run-1", state: "queued" },
          202,
        ),
        "GET /api/v1/search/reindex/run-1": () =>
          json({ id: "run-1", state: states.shift() ?? "completed" }),
      },
    });
    const rebuild = await screen.findByRole("button", {
      name: "Rebuild search index",
    });
    await user.click(rebuild);
    expect(
      await screen.findByText("Rebuilding the search index…"),
    ).toBeTruthy();
    expect(rebuild.hasAttribute("disabled")).toBe(true);
    await vi.advanceTimersByTimeAsync(5000);
    expect(
      await screen.findByText("The search index was rebuilt."),
    ).toBeTruthy();
    expect(rebuild.hasAttribute("disabled")).toBe(false);
  });

  it("failed_status_check_reenables_rebuild", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    openAdmin({
      route: "/search",
      api: {
        ...api,
        "POST /api/v1/search/reindex": json(
          { id: "run-1", state: "queued" },
          202,
        ),
        "GET /api/v1/search/reindex/run-1": problem(
          503,
          "urn:stube:problem:unavailable",
          "Stube is busy",
        ),
      },
    });
    const rebuild = await screen.findByRole("button", {
      name: "Rebuild search index",
    });
    await user.click(rebuild);
    await vi.advanceTimersByTimeAsync(3000);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Stube is busy",
    );
    expect(rebuild.hasAttribute("disabled")).toBe(false);
  });

  it("language_change_replaces_old_status", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/search",
      api: {
        ...api,
        "POST /api/v1/search/reindex": json(
          { id: "run-1", state: "completed" },
          202,
        ),
        "PUT /api/v1/search/settings": json({ language: "german" }),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Rebuild search index" }),
    );
    await screen.findByText("The search index was rebuilt.");
    await user.click(await language());
    await user.click(screen.getByRole("option", { name: "German" }));
    expect(
      await screen.findByText(
        "The search index is being rebuilt for the new language.",
      ),
    ).toBeTruthy();
    expect(screen.queryByText("The search index was rebuilt.")).toBeNull();
  });

  it("language_locked_while_rebuilding", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/search",
      api: {
        ...api,
        "POST /api/v1/search/reindex": json(
          { id: "run-1", state: "running" },
          202,
        ),
        "GET /api/v1/search/reindex/run-1": json({
          id: "run-1",
          state: "running",
        }),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Rebuild search index" }),
    );
    await screen.findByText("Rebuilding the search index…");
    expect((await language()).getAttribute("aria-disabled")).toBe("true");
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({ route: "/search", api });
    await language();
    expect(await axeViolations(el)).toEqual([]);
  });
});

const STATUS = "GET /api/photos/v1/status";
const SAVE = "PATCH /api/v1/settings/photos/household";
const LABEL = "Find photos by what they show";
const photos = (enabled: boolean, state?: string) => ({
  ...api,
  "GET /.well-known/stube": { ...discovery, modules: [{ id: "photos" }] },
  [STATUS]: {
    intelligence: {
      semantic: { enabled, reading: false },
      ...(state && { worker: { state } }),
    },
  },
});
const photoSwitch = () => screen.findByRole("switch", { name: LABEL });
/** The page once every request was answered. */
const settled = async (ctx: ReturnType<typeof openAdmin>["ctx"]) => {
  await language();
  await vi.waitFor(() => {
    expect(ctx.calls.api).toContain(STATUS);
  });
  await new Promise((resolve) => setTimeout(resolve));
};

describe("Admin: finding photos by what they show", () => {
  it("the_switch_is_missing_for_a_member", async () => {
    const { ctx } = openAdmin({ route: "/search", api: photos(true) });
    await settled(ctx);
    expect(screen.queryByRole("switch", { name: LABEL })).toBeNull();
    expect(screen.queryByText(/photo worker/)).toBeNull();
  });

  it("switching_off_asks_first", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openAdmin({
      route: "/search",
      api: {
        ...photos(true, "ready"),
        [SAVE]: async (r: Request) => {
          bodies.push(await r.json());
          return json({});
        },
      },
    });
    const toggle = await photoSwitch();
    await user.click(toggle);
    const question = await screen.findByRole("dialog");
    expect(question.textContent).toContain("deletes what it read");
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(bodies).toEqual([]);
    expect(toggle.getAttribute("aria-checked")).toBe("true");

    await user.click(toggle);
    await user.click(screen.getByRole("button", { name: "Switch off" }));
    await vi.waitFor(() => {
      expect(toggle.getAttribute("aria-checked")).toBe("false");
    });
    await user.click(toggle);
    await vi.waitFor(() => {
      expect(bodies).toEqual([
        { semantic_search: false },
        { semantic_search: true },
      ]);
    });
  });

  it("a_refused_change_goes_back", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/search",
      api: {
        ...photos(false, "ready"),
        [SAVE]: problem(403, "urn:stube:problem:forbidden", "Not allowed"),
      },
    });
    const toggle = await photoSwitch();
    await user.click(toggle);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Not allowed",
    );
    expect(toggle.getAttribute("aria-checked")).toBe("false");
  });

  it("an_admin_reads_that_no_worker_is_set_up", async () => {
    const { el } = openAdmin({
      route: "/search",
      api: photos(true, "not-configured"),
    });
    await screen.findByText(/photo worker is not set up on this server/);
    const guide = screen.getByRole("link", { name: "Set up the photo worker" });
    expect(guide.getAttribute("href")).toBe(
      "https://getstube.dev/docs/photo-worker/",
    );
    expect(await axeViolations(el)).toEqual([]);
  });

  it("an_admin_reads_that_the_worker_does_not_answer", async () => {
    openAdmin({ route: "/search", api: photos(true, "unreachable") });
    await screen.findByText(/has not answered for a while/);
  });

  it("no_worker_line_when_switched_off", async () => {
    openAdmin({ route: "/search", api: photos(false, "not-configured") });
    await photoSwitch();
    expect(screen.queryByText(/photo worker/)).toBeNull();
  });
});
