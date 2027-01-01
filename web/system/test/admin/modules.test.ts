import { screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const PATH = "/api/v1/admin/module-packages";
const LIST = `GET ${PATH}`;
const SHA = "ab".repeat(32);

const action = (name: string, effect: string, more: object = {}) => ({
  action: name,
  title: name,
  description: `About ${name}`,
  effect,
  asks: effect === "delete",
  ...more,
});
const version = (id: string, number: string, more: object = {}) => ({
  id,
  repository: "ada/inventory",
  version: number,
  state: "ready",
  failure: null,
  failure_detail: null,
  module_id: "inventory",
  module_name: "Inventory",
  sha256: SHA,
  actions: [action("Add item", "write")],
  used_before: false,
  last_approved: false,
  running: false,
  not_running: null,
  requested_at: "2027-01-01T00:00:00Z",
  ...more,
});
const running = { state: "approved", running: true, last_approved: true };

const api = (items: object[], more: object = {}) => ({
  "GET /api/v1/me": { instance_admin: true },
  [LIST]: { items },
  ...more,
});

type User = ReturnType<typeof userEvent.setup>;
const press = async (user: User, name: string | RegExp) => {
  await user.click(await screen.findByRole("button", { name }));
};
const list = async () =>
  within(await screen.findByRole("list", { name: "Versions of modules" }));
const show = async (items: object[], more: object = {}) => {
  const user = userEvent.setup();
  const opened = openAdmin({ route: "/modules", api: api(items, more) });
  await press(user, "Show modules");
  return { user, ...opened };
};

afterEach(() => {
  vi.useRealTimers();
});

describe("Admin: modules from releases", () => {
  it("asks_for_the_admin_sign_in_only_after_a_click", async () => {
    const { ctx } = openAdmin({ route: "/modules", api: api([]) });
    const button = await screen.findByRole("button", { name: "Show modules" });
    expect(ctx.calls.api).not.toContain(LIST);
    await userEvent.setup().click(button);
    expect(await screen.findByText(/No module was installed/)).toBeTruthy();
    expect(ctx.calls.api).toContain(LIST);
  });

  it("is_not_listed_for_a_household_admin", async () => {
    openAdmin({ route: "/apps", api: { "GET /api/v1/me": {} } });
    const sections = within(await screen.findByRole("navigation"));
    await sections.findByRole("link", { name: "Apps" });
    expect(sections.queryByRole("link", { name: "Modules" })).toBeNull();
  });

  it("shows_what_a_first_version_can_do_and_approves_exactly_that", async () => {
    const sent: unknown[] = [];
    let approved = false;
    const { user, el, ctx } = await show([], {
      [LIST]: () =>
        json({
          items: [
            approved
              ? version("1", "1.0.0", {
                  state: "approved",
                  not_running: "restart-needed",
                })
              : version("1", "1.0.0", {
                  actions: [
                    action("List items", "read"),
                    action("Clear list", "delete"),
                  ],
                }),
          ],
        }),
      [`POST ${PATH}/1/approval`]: async (request: Request) => {
        sent.push([
          await request.json(),
          Boolean(request.headers.get("Idempotency-Key")),
        ]);
        approved = true;
        return json(version("1", "1.0.0", { state: "approved" }));
      },
    });
    await press(user, "Review Inventory 1.0.0");
    const dialog = within(
      await screen.findByRole("dialog", { name: "Let Inventory 1.0.0 run?" }),
    );
    expect(dialog.getByText("ada/inventory")).toBeTruthy();
    expect(dialog.getByText(SHA)).toBeTruthy();
    expect(dialog.getByText("About Clear list")).toBeTruthy();
    expect(dialog.getByText("Reads records.")).toBeTruthy();
    expect(
      dialog.getByText("Can delete records. An assistant asks every time."),
    ).toBeTruthy();
    expect(dialog.queryByText("New")).toBeNull();
    expect(dialog.queryByText(/was used on this server before/)).toBeNull();
    expect(await axeViolations(el)).toEqual([]);

    await user.click(dialog.getByRole("button", { name: "Approve" }));
    expect(
      await (await list()).findByText("Starts with the next restart"),
    ).toBeTruthy();
    expect(screen.getByText(/Restart Stube to finish/)).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(sent).toEqual([[{ sha256: SHA }, true]]);
    expect(ctx.calls.toast[0]?.message).toContain(
      "starts with the next restart",
    );
  });

  it("marks_what_a_later_version_may_do_more", async () => {
    const { user } = await show([
      version("2", "1.1.0", {
        actions: [
          action("Same", "write"),
          action("Stronger", "delete"),
          action("Silent", "write", { asks: false }),
          action("Weaker", "read"),
          action("Added", "read"),
        ],
      }),
      version("1", "1.0.0", {
        ...running,
        actions: [
          action("Same", "write"),
          action("Stronger", "write"),
          action("Silent", "write", { asks: true }),
          action("Weaker", "write"),
          action("Removed", "read"),
        ],
      }),
      version("3", "9.0.0", {
        ...running,
        module_id: "other",
        module_name: "Other",
        actions: [action("Added", "read")],
      }),
    ]);
    await press(user, "Review Inventory 1.1.0");
    const can = await screen.findByRole("list", {
      name: "What it can do",
    });
    const names = within(can)
      .getAllByRole("listitem")
      .map((item) =>
        item.firstElementChild?.textContent.replace(/\s+/g, " ").trim(),
      );
    expect(names).toEqual([
      "Same",
      "Stronger Can do more than before",
      "Silent Can do more than before",
      "Weaker",
      "Added New",
    ]);
    const gone = screen.getByRole("list", { name: "No longer there" });
    expect(within(gone).getByText("Removed")).toBeTruthy();
  });

  it("says_that_records_of_an_earlier_module_are_there", async () => {
    const { user } = await show([version("1", "1.0.0", { used_before: true })]);
    await press(user, "Review Inventory 1.0.0");
    expect(
      await screen.findByText(
        /A module with this ID was used on this server before/,
      ),
    ).toBeTruthy();
  });

  it("warns_before_the_version_that_runs_is_deleted", async () => {
    const { user } = await show([
      version("3", "1.2.0"),
      version("2", "1.1.0", {
        state: "approved",
        not_running: "restart-needed",
        last_approved: true,
      }),
      version("1", "1.0.0", { state: "retired", running: true }),
    ]);
    expect(
      (await list()).getByText("Runs until the next restart"),
    ).toBeTruthy();
    await press(user, "Review Inventory 1.2.0");
    expect(
      await screen.findByText(/only 1.1.0 is kept to go back to/),
    ).toBeTruthy();
    await press(user, "Cancel");
    // Going back to the running one deletes nothing.
    await press(user, "Go back to Inventory 1.0.0");
    await screen.findByRole("dialog", { name: "Let Inventory 1.0.0 run?" });
    expect(screen.queryByText(/is kept to go back to/)).toBeNull();
  });

  it("keeps_the_review_open_when_the_approval_is_refused", async () => {
    const { user } = await show([version("1", "1.0.0")], {
      [`POST ${PATH}/1/approval`]: () =>
        problem(409, "urn:stube:problem:conflict", "Conflict", {
          detail: "Another module on this server has this ID.",
        }),
    });
    await press(user, "Review Inventory 1.0.0");
    await press(user, "Approve");
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Another module on this server");
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("says_why_a_version_failed_and_lets_it_go", async () => {
    const { user, ctx } = await show(
      [
        version("1", "1.0.0", {
          state: "failed",
          failure: "release-changeable",
          module_name: null,
          module_id: null,
          sha256: null,
          actions: [],
        }),
        version("2", "2.0.0", {
          state: "failed",
          failure: "cannot-run",
          failure_detail: "it imports files",
        }),
        version("3", "3.0.0", { state: "failed", failure: "of-a-later-stube" }),
      ],
      { [`DELETE ${PATH}/1`]: () => json(undefined, 204) },
    );
    const rows = await list();
    expect(rows.getByText(/turn on immutable releases/)).toBeTruthy();
    expect(rows.getByText("it imports files")).toBeTruthy();
    expect(rows.getByText("This version cannot be installed.")).toBeTruthy();
    expect(rows.queryByRole("button", { name: /Review/ })).toBeNull();
    await press(user, "Discard ada/inventory 1.0.0");
    await waitFor(() => {
      expect(screen.queryByText("ada/inventory 1.0.0")).toBeNull();
    });
    expect(ctx.calls.api).toContain(`DELETE ${PATH}/1`);
  });

  it("fetches_a_version_and_says_when_it_is_ready", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const sent: unknown[] = [];
    const states = ["fetching", "checking", "ready"];
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    let asked = false;
    const { ctx } = openAdmin({
      route: "/modules",
      api: api([], {
        [LIST]: () =>
          json({
            items: asked
              ? [version("1", "1.0.0", { state: states.shift() ?? "ready" })]
              : [],
          }),
        [`POST ${PATH}`]: async (request: Request) => {
          sent.push(await request.json());
          asked = true;
          return json(version("1", "1.0.0", { state: "fetching" }), 202);
        },
      }),
    });
    await press(user, "Show modules");
    await press(user, "Add a module…");
    await user.type(
      screen.getByLabelText("Repository on GitHub"),
      " ada/inventory ",
    );
    await user.type(screen.getByLabelText("Version"), "1.0.0");
    await press(user, "Fetch");
    expect(
      await (await list()).findByText("Fetching it from GitHub…"),
    ).toBeTruthy();
    expect(sent).toEqual([{ repository: "ada/inventory", version: "1.0.0" }]);
    await vi.advanceTimersByTimeAsync(10_000);
    await screen.findByRole("button", { name: "Review Inventory 1.0.0" });
    expect(ctx.calls.toast.map((notice) => notice.message)).toEqual([
      "Inventory 1.0.0 is ready for your review.",
    ]);
    const reads = ctx.calls.api.filter((call) => call === LIST).length;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(ctx.calls.api.filter((call) => call === LIST)).toHaveLength(reads);
  });

  it("shows_which_field_the_server_refused", async () => {
    const { user } = await show([], {
      [`POST ${PATH}`]: () =>
        problem(400, "urn:stube:problem:validation", "Invalid", {
          errors: [
            { pointer: "/version", detail: "must be one exact version" },
          ],
        }),
    });
    await press(user, "Add a module…");
    await user.type(
      screen.getByLabelText("Repository on GitHub"),
      "ada/inventory",
    );
    await user.type(screen.getByLabelText("Version"), "^1");
    await press(user, "Fetch");
    await screen.findByText("must be one exact version");
    const field = screen.getByLabelText("Version");
    expect(field.getAttribute("aria-invalid")).toBe("true");
  });

  it("stops_a_module_after_a_question", async () => {
    let stopped = false;
    const { user } = await show([], {
      [LIST]: () =>
        json({
          items: [
            version(
              "1",
              "1.0.0",
              stopped ? { state: "retired", running: true } : running,
            ),
          ],
        }),
      [`DELETE ${PATH}/1/approval`]: () => {
        stopped = true;
        return json(undefined, 204);
      },
    });
    expect((await list()).getByText("Running")).toBeTruthy();
    expect(screen.queryByText(/Restart Stube to finish/)).toBeNull();
    await press(user, "Stop Inventory 1.0.0");
    const dialog = screen.getByRole("dialog", {
      name: "Stop Inventory 1.0.0?",
    });
    expect(dialog.textContent).toContain("Its records stay");
    await user.click(within(dialog).getByRole("button", { name: "Stop" }));
    expect(
      await (await list()).findByText("Runs until the next restart"),
    ).toBeTruthy();
    expect(screen.getByText(/Restart Stube to finish/)).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("compares_and_warns_also_after_the_last_version_was_stopped", async () => {
    const { user } = await show([
      version("3", "1.2.0", { actions: [action("Add item", "delete")] }),
      version("2", "1.1.0", { state: "retired", last_approved: true }),
      version("1", "1.0.0", { state: "retired", running: true }),
    ]);
    await press(user, "Review Inventory 1.2.0");
    expect(await screen.findByText("Can do more than before")).toBeTruthy();
    expect(screen.getByText(/To keep 1.0.0, cancel and go back/)).toBeTruthy();
    await press(user, "Cancel");
    // Nothing is new in the version that was approved last, and nothing is deleted.
    await press(user, "Start again: Inventory 1.1.0");
    expect(
      await screen.findByRole("button", { name: "Start again" }),
    ).toBeTruthy();
    expect(screen.queryByText(/still runs/)).toBeNull();
    expect(screen.queryByText("New")).toBeNull();
  });

  it("compares_with_what_another_administrator_approved_meanwhile", async () => {
    let updated = false;
    const { user } = await show([], {
      [LIST]: () =>
        json({
          items: [
            version("3", "1.2.0", { actions: [action("Share", "write")] }),
            version("2", "1.1.0", {
              actions: [action("Share", "write")],
              ...(updated ? { state: "approved", last_approved: true } : {}),
            }),
            version("1", "1.0.0", {
              ...running,
              ...(updated ? { state: "retired", last_approved: false } : {}),
            }),
          ],
        }),
    });
    await screen.findByRole("button", { name: "Review Inventory 1.2.0" });
    updated = true;
    await press(user, "Review Inventory 1.2.0");
    expect(await screen.findByText(/only 1.1.0 is kept/)).toBeTruthy();
    expect(screen.queryByText("New")).toBeNull();
  });

  it("does_not_open_a_review_on_an_old_list_when_the_window_gets_the_focus", async () => {
    let asked = 0;
    let answer: (response: Response) => void = () => undefined;
    const waiting = { running: false, not_running: "restart-needed" };
    const old = [
      version("3", "1.2.0"),
      version("2", "1.1.0"),
      version("1", "1.0.0", { ...running, ...waiting }),
    ];
    const { user } = await show([], {
      [LIST]: () =>
        ++asked === 2
          ? new Promise<Response>((resolve) => {
              answer = resolve;
            })
          : json({ items: old }),
    });
    await press(user, "Review Inventory 1.2.0");
    // As after the window of a sign-in closed.
    window.dispatchEvent(new Event("focus"));
    answer(
      json({
        items: [
          version("3", "1.2.0"),
          version("2", "1.1.0", { ...running, ...waiting }),
          version("1", "1.0.0", { state: "retired", running: true }),
        ],
      }),
    );
    expect(await screen.findByText(/only 1.1.0 is kept/)).toBeTruthy();
    expect(asked).toBe(2);
  });

  it("reads_again_for_a_review_after_a_change_overtook_the_read", async () => {
    let asked = 0;
    let answer: (response: Response) => void = () => undefined;
    const { user } = await show([], {
      [LIST]: () =>
        ++asked === 2
          ? new Promise<Response>((resolve) => {
              answer = resolve;
            })
          : json({
              items: [
                version("3", "1.2.0"),
                version("2", "1.1.0", { state: "failed" }),
                version("1", "1.0.0", {
                  ...running,
                  ...(asked > 2 ? { version: "1.0.1", running: false } : {}),
                }),
              ].filter((v) => asked === 1 || v.id !== "2"),
            }),
      [`DELETE ${PATH}/2`]: () => json(undefined, 204),
    });
    await press(user, "Review Inventory 1.2.0");
    await press(user, "Discard Inventory 1.1.0");
    await waitFor(() => {
      expect(screen.queryByText("Inventory 1.1.0")).toBeNull();
    });
    answer(json({ items: [version("3", "1.2.0")] }));
    await screen.findByRole("dialog", { name: "Let Inventory 1.2.0 run?" });
    expect(asked).toBe(3);
    expect(screen.getByText("Inventory 1.0.1")).toBeTruthy();
  });

  it("drops_the_error_of_a_read_once_one_succeeds", async () => {
    let down = false;
    const { user, ctx } = await show([], {
      [LIST]: () => {
        if (down) throw new TypeError("fetch failed");
        return json({
          items: [
            version("1", "1.0.0", {
              ...running,
              running: false,
              not_running: "restart-needed",
            }),
            version("2", "1.1.0"),
          ],
        });
      },
      [`DELETE ${PATH}/1/approval`]: () => json(undefined, 204),
    });
    await screen.findByText("Starts with the next restart");
    down = true;
    await press(user, "Review Inventory 1.1.0");
    await screen.findByRole("alert");
    down = false;
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).toBeNull();
    });
    // It never ran, so nothing ends.
    await press(user, "Stop Inventory 1.0.0");
    await press(user, "Stop");
    await waitFor(() => {
      expect(ctx.calls.toast.map((notice) => notice.message)).toEqual([
        "Inventory 1.0.0 will not start.",
      ]);
    });
  });

  it("shows_a_version_whose_answer_was_lost", async () => {
    let added = false;
    const { user } = await show([], {
      [LIST]: () =>
        json({
          items: added ? [version("1", "1.0.0", { state: "failed" })] : [],
        }),
      [`POST ${PATH}`]: () => {
        added = true;
        throw new TypeError("connection lost");
      },
    });
    await press(user, "Add a module…");
    await user.type(screen.getByLabelText("Repository on GitHub"), "a/b");
    await user.type(screen.getByLabelText("Version"), "1.0.0");
    await press(user, "Fetch");
    await screen.findByText("Inventory 1.0.0");
  });

  it("keeps_looking_after_the_server_did_not_answer", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const answers = ["fetching", "down", "down", "ready"];
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    openAdmin({
      route: "/modules",
      api: api([], {
        [LIST]: () => {
          const state = answers.shift() ?? "ready";
          if (state === "down") throw new TypeError("fetch failed");
          return json({ items: [version("1", "1.0.0", { state })] });
        },
      }),
    });
    await press(user, "Show modules");
    await screen.findByText("Fetching it from GitHub…");
    await vi.advanceTimersByTimeAsync(3_000 + 6_000 + 12_000);
    await screen.findByRole("button", { name: "Review Inventory 1.0.0" });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("stops_looking_once_the_sign_in_ended", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    let asked = 0;
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    openAdmin({
      route: "/modules",
      api: api([], {
        [LIST]: () =>
          ++asked === 1
            ? json({ items: [version("1", "1.0.0", { state: "fetching" })] })
            : problem(401, "urn:stube:problem:unauthenticated", "Sign in"),
      }),
    });
    await press(user, "Show modules");
    await screen.findByText("Fetching it from GitHub…");
    await vi.advanceTimersByTimeAsync(200_000);
    expect(await screen.findByRole("alert")).toBeTruthy();
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(10_000);
    expect(asked).toBe(2);
  });

  it("notices_the_restart_when_somebody_comes_back", async () => {
    let restarted = false;
    await show([], {
      [LIST]: () =>
        json({
          items: [
            version("1", "1.0.0", {
              ...running,
              ...(restarted
                ? {}
                : { running: false, not_running: "restart-needed" }),
            }),
          ],
        }),
    });
    await screen.findByText(/Restart Stube to finish/);
    restarted = true;
    window.dispatchEvent(new Event("focus"));
    expect(await screen.findByText("Running")).toBeTruthy();
    expect(screen.queryByText(/Restart Stube to finish/)).toBeNull();
  });

  it("stays_open_until_the_answer_came", async () => {
    let answer: (response: Response) => void = () => undefined;
    const { user } = await show([version("1", "1.0.0")], {
      [`POST ${PATH}/1/approval`]: () =>
        new Promise<Response>((resolve) => {
          answer = resolve;
        }),
    });
    await press(user, "Review Inventory 1.0.0");
    await press(user, "Approve");
    const cancel = screen.getByRole<HTMLButtonElement>("button", {
      name: "Cancel",
    });
    expect(cancel.disabled).toBe(true);
    answer(
      problem(409, "urn:stube:problem:conflict", "Conflict", {
        detail: "Another module on this server has this ID.",
      }),
    );
    expect(
      within(screen.getByRole("dialog")).getByText("What it can do"),
    ).toBeTruthy();
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Another module",
    );
    expect(cancel.disabled).toBe(false);
  });

  it("drops_an_answer_that_is_older_than_a_change", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const both = [
      version("2", "2.0.0", { state: "fetching" }),
      version("1", "1.0.0", { state: "failed" }),
    ];
    let asked = 0;
    let late: (response: Response) => void = () => undefined;
    openAdmin({
      route: "/modules",
      api: api([], {
        [LIST]: () =>
          ++asked === 2
            ? new Promise<Response>((resolve) => {
                late = resolve;
              })
            : json({ items: asked === 1 ? both : both.slice(0, 1) }),
        [`DELETE ${PATH}/1`]: () => json(undefined, 204),
      }),
    });
    await press(user, "Show modules");
    await screen.findByText("Inventory 1.0.0");
    await vi.advanceTimersByTimeAsync(3_000);
    expect(asked).toBe(2);
    await press(user, "Discard Inventory 1.0.0");
    await waitFor(() => {
      expect(screen.queryByText("Inventory 1.0.0")).toBeNull();
    });
    late(json({ items: both }));
    await vi.advanceTimersByTimeAsync(100);
    expect(screen.queryByText("Inventory 1.0.0")).toBeNull();
  });

  it("keeps_the_focus_near_a_button_that_went_away", async () => {
    let state: object = {};
    const { user, ctx } = await show([], {
      [LIST]: () =>
        json({
          items: [
            version("1", "1.0.0", state),
            version("2", "2.0.0", { state: "failed" }),
          ],
        }),
      [`POST ${PATH}/1/approval`]: () => {
        state = running;
        return json(version("1", "1.0.0", running));
      },
      [`DELETE ${PATH}/1/approval`]: () => {
        state = { state: "retired", running: true, last_approved: true };
        return json(undefined, 204);
      },
      [`DELETE ${PATH}/2`]: () => json(undefined, 204),
    });
    const focused = (text: string) =>
      waitFor(() => {
        expect(document.activeElement).not.toBe(document.body);
        expect(document.activeElement?.textContent).toContain(text);
      });
    await press(user, "Review Inventory 1.0.0");
    await press(user, "Approve");
    await focused("Inventory 1.0.0");
    expect(ctx.calls.toast[0]?.message).toBe("Inventory 1.0.0 keeps running.");
    await press(user, "Stop Inventory 1.0.0");
    await press(user, "Stop");
    await focused("Inventory 1.0.0");
    await press(user, "Discard Inventory 2.0.0");
    await focused("Modules");
  });
});
