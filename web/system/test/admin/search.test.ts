import { screen, within } from "@testing-library/svelte";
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

const FACES = "Recognise people in photos";
const DELETE = "DELETE /api/photos/v1/faces";
type FaceData = "none" | "stored" | "deleting";

/** A household whose state follows what is asked of it, and everything that was asked. */
function household(
  start: {
    enabled: boolean;
    data?: FaceData;
    semantic?: boolean;
    worker?: string | null;
  },
  extra: Record<string, unknown> = {},
) {
  const state: { enabled: boolean; data: FaceData } = {
    data: "none",
    ...start,
  };
  const asked: unknown[] = [];
  const worker = start.worker === undefined ? "ready" : start.worker;
  const shown = {
    ...photos(false),
    [STATUS]: () =>
      json({
        intelligence: {
          semantic: { enabled: start.semantic ?? false, reading: false },
          faces: worker ? state : { enabled: state.enabled },
          ...(worker && { worker: { state: worker } }),
        },
      }),
    [SAVE]: async (r: Request) => {
      const body = (await r.json()) as { face_recognition: boolean };
      asked.push(body);
      state.enabled = body.face_recognition;
      return json({});
    },
    [DELETE]: (r: Request) => {
      asked.push(r.headers.get("idempotency-key"));
      state.data = "deleting";
      return json({ job: "stube:core:job:1" }, 202);
    },
    ...extra,
  };
  const { ctx, el } = openAdmin({ route: "/search", api: shown });
  return { state, asked, ctx, el };
}
const faceSwitch = () => screen.findByRole("switch", { name: FACES });

describe("Admin: recognising people in photos", () => {
  it("the_face_switch_is_missing_for_a_member_and_on_an_older_server", async () => {
    const { ctx } = household({ enabled: true, worker: null });
    await settled(ctx);
    expect(screen.queryByRole("switch", { name: FACES })).toBeNull();

    document.body.replaceChildren();
    openAdmin({ route: "/search", api: photos(false, "ready") });
    await photoSwitch();
    expect(screen.queryByRole("switch", { name: FACES })).toBeNull();
  });

  it("switching_on_asks_first_and_says_what_it_means", async () => {
    const user = userEvent.setup();
    const { asked, el } = household({ enabled: false });
    const toggle = await faceSwitch();

    await user.click(toggle);
    const question = await screen.findByRole("dialog");
    for (const words of [
      "all photos of this household",
      "Ask the people in your photos first",
      "stays on this server",
      "delete all of it at any time",
    ])
      expect(question.textContent).toContain(words);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(asked).toEqual([]);
    expect(toggle.getAttribute("aria-checked")).toBe("false");

    await user.click(toggle);
    await user.click(screen.getByRole("button", { name: "Switch on" }));
    await vi.waitFor(() => {
      expect(toggle.getAttribute("aria-checked")).toBe("true");
    });
    expect(asked).toEqual([{ face_recognition: true }]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("switching_off_keeps_the_faces_and_offers_to_delete_them", async () => {
    const user = userEvent.setup();
    const { asked } = household({ enabled: true, data: "stored" });
    const toggle = await faceSwitch();
    expect(
      screen.queryByRole("button", { name: "Delete all face data" }),
    ).toBeNull();

    await user.click(toggle);

    await screen.findByRole("button", { name: "Delete all face data" });
    expect(asked).toEqual([{ face_recognition: false }]);
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    expect(screen.getByText(/are still stored/)).toBeTruthy();
  });

  it("a_refused_face_change_goes_back", async () => {
    const user = userEvent.setup();
    household(
      { enabled: true },
      { [SAVE]: problem(403, "urn:stube:problem:forbidden", "Not allowed") },
    );
    const toggle = await faceSwitch();
    await user.click(toggle);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Not allowed",
    );
    expect(toggle.getAttribute("aria-checked")).toBe("true");
  });

  it("deleting_asks_first_and_is_followed_to_its_end", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { state, asked } = household({ enabled: false, data: "stored" });
    await user.click(
      await screen.findByRole("button", { name: "Delete all face data" }),
    );
    const question = await screen.findByRole("dialog");
    expect(question.textContent).toContain("cannot be undone");
    expect(asked).toEqual([]);

    await user.click(
      within(question).getByRole("button", { name: "Delete all face data" }),
    );
    await screen.findByText("All face data is being deleted…");
    expect(asked).toEqual([expect.stringMatching(/^".+"$/)]);
    await vi.advanceTimersByTimeAsync(7000);
    expect(screen.getByText("All face data is being deleted…")).toBeTruthy();

    state.data = "none";
    await vi.advanceTimersByTimeAsync(4000);
    expect(await screen.findByText("All face data was deleted.")).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Delete all face data" }),
    ).toBeNull();
  });

  it("says_that_a_deletion_ended_before_it_was_seen", async () => {
    const user = userEvent.setup();
    const { state } = household(
      { enabled: false, data: "stored" },
      {
        [DELETE]: () => {
          state.data = "none";
          return json({ job: "stube:core:job:1" }, 202);
        },
      },
    );
    await user.click(
      await screen.findByRole("button", { name: "Delete all face data" }),
    );
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "Delete all face data",
      }),
    );
    const line = await screen.findByText("All face data was deleted.");
    await vi.waitFor(() => {
      expect(document.activeElement).toBe(line.parentElement);
    });
  });

  it("a_saved_switch_stays_when_the_state_cannot_be_read", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    let broken = false;
    const { asked } = household(
      { enabled: true, data: "stored" },
      {
        [STATUS]: () =>
          broken
            ? problem(500, "urn:stube:problem:internal", "Broken")
            : json({
                intelligence: {
                  semantic: { enabled: false, reading: false },
                  faces: { enabled: asked.length === 0, data: "stored" },
                  worker: { state: "ready" },
                },
              }),
      },
    );
    const toggle = await faceSwitch();
    broken = true;
    await user.click(toggle);

    await screen.findByText(/Broken/);
    expect(asked).toEqual([{ face_recognition: false }]);
    expect(toggle.getAttribute("aria-checked")).toBe("false");

    broken = false;
    await vi.advanceTimersByTimeAsync(4000);
    await vi.waitFor(() => {
      expect(screen.queryByText(/Broken/)).toBeNull();
    });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
  });

  it("follows_a_deletion_while_another_switch_is_saved", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    let data: FaceData = "deleting";
    let hold: Promise<void> | undefined;
    let reads = 0;
    household(
      { enabled: false },
      {
        [STATUS]: async () => {
          reads += 1;
          const answer = json({
            intelligence: {
              semantic: { enabled: false, reading: false },
              faces: { enabled: false, data },
              worker: { state: "ready" },
            },
          });
          await hold;
          return answer;
        },
        [SAVE]: () => json({}),
      },
    );
    await screen.findByText("All face data is being deleted…");
    let release: () => void = () => undefined;
    hold = new Promise((resolve) => {
      release = resolve;
    });
    const before = reads;
    await vi.advanceTimersByTimeAsync(3500);
    expect(reads).toBe(before + 1);

    await user.click(await photoSwitch());
    await vi.advanceTimersByTimeAsync(100);
    hold = undefined;
    release();
    data = "none";
    await vi.advanceTimersByTimeAsync(7000);

    expect(await screen.findByText("All face data was deleted.")).toBeTruthy();
  });

  it("reads_the_switch_again_when_the_answer_was_lost", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { state } = household(
      { enabled: true },
      {
        [SAVE]: () => {
          state.enabled = false;
          return problem(502, "about:blank", "Lost");
        },
      },
    );
    const toggle = await faceSwitch();
    await user.click(toggle);
    await screen.findByText(/Lost/);

    await vi.advanceTimersByTimeAsync(4000);

    await vi.waitFor(() => {
      expect(toggle.getAttribute("aria-checked")).toBe("false");
    });
  });

  it("a_deletion_after_another_change_is_another_request", async () => {
    const user = userEvent.setup();
    const keys: unknown[] = [];
    household(
      { enabled: false, data: "stored" },
      {
        [DELETE]: (r: Request) => {
          keys.push(r.headers.get("idempotency-key"));
          return problem(500, "urn:stube:problem:internal", "Broken");
        },
      },
    );
    const ask = async () => {
      await user.click(
        await screen.findByRole("button", { name: "Delete all face data" }),
      );
      await user.click(
        within(await screen.findByRole("dialog")).getByRole("button", {
          name: "Delete all face data",
        }),
      );
      await screen.findByText(/Broken/);
    };
    await ask();
    const toggle = await faceSwitch();
    await user.click(toggle);
    await user.click(screen.getByRole("button", { name: "Switch on" }));
    await vi.waitFor(() => {
      expect(toggle.getAttribute("aria-checked")).toBe("true");
    });
    await user.click(toggle);
    await ask();
    expect(keys).toHaveLength(2);
    expect(keys[1]).not.toBe(keys[0]);
  });

  it("an_unanswered_deletion_is_sent_again_as_the_same_request", async () => {
    const user = userEvent.setup();
    const keys: unknown[] = [];
    household(
      { enabled: false, data: "stored" },
      {
        [DELETE]: (r: Request) => {
          keys.push(r.headers.get("idempotency-key"));
          return problem(500, "urn:stube:problem:internal", "Broken");
        },
      },
    );
    for (let time = 0; time < 2; time += 1) {
      await user.click(
        await screen.findByRole("button", { name: "Delete all face data" }),
      );
      await user.click(
        within(await screen.findByRole("dialog")).getByRole("button", {
          name: "Delete all face data",
        }),
      );
      await screen.findByText(/Broken/);
    }
    expect(keys).toHaveLength(2);
    expect(keys[1]).toBe(keys[0]);
  });

  it("an_admin_reads_that_nobody_is_found_without_the_worker", async () => {
    household({ enabled: true, worker: "not-configured" });
    await screen.findByText(/People cannot be found in photos yet/);
    expect(
      screen.getByRole("link", { name: "Set up the photo worker" }),
    ).toBeTruthy();
  });
});
