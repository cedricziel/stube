import { fireEvent, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import {
  fourthRunId,
  problem,
  rule,
  ruleId,
  run,
  runId,
  secondRuleId,
  secondRunId,
  thirdRunId,
  type Run,
} from "./fake.ts";
import { closeAll, household, open } from "./household.ts";

afterEach(async () => {
  vi.useRealTimers();
  delete (document as unknown as Record<string, unknown>)["hidden"];
  await closeAll();
});

const history = (id = ruleId) => `/rule/${id}/history`;

async function openHistory(
  fake = household(),
  options: { id?: string; locale?: string } = {},
) {
  return open(fake, history(options.id ?? ruleId), options.locale ?? "en");
}

const reads = (
  fake: ReturnType<typeof household>,
  path: string,
  method = "GET",
) => fake.sent.filter((call) => call.method === method && call.path === path);

/** Waits until the fake server has answered everything and the page has caught up. */
async function answered(fake: ReturnType<typeof household>): Promise<void> {
  await vi.advanceTimersByTimeAsync(0);
  let quiet = 0;
  await vi.waitFor(
    () => {
      quiet = fake.openRequests === 0 ? quiet + 1 : 0;
      expect(quiet).toBeGreaterThanOrEqual(2);
    },
    { interval: 1 },
  );
}

function need<T>(value: T | undefined): T {
  if (value === undefined) throw new Error("missing value");
  return value;
}

const formatted = (at: string, locale = "en") =>
  new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "UTC",
  }).format(new Date(at));

test("web_run_detail_retry_and_denial", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  const { view } = await openHistory(fake);
  const heading = await view.findByRole("heading", { name: "History" });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  expect(await view.findByText("Milk")).toBeTruthy();
  expect(view.getByText("Pantry → Shopping")).toBeTruthy();
  const line = await view.findByRole("listitem");
  const item = within(line);
  expect(
    item.getByText("Did not work because of a temporary problem."),
  ).toBeTruthy();
  expect(item.getByText("The item may already be on the list.")).toBeTruthy();
  const at = run().created_at ?? "";
  const time = line.querySelector("time");
  expect(time?.getAttribute("datetime")).toBe(at);
  expect(time?.textContent).toBe(formatted(at));
  expect(
    view.getAllByText(
      "An item that is already on the list is not added twice.",
    ),
  ).toHaveLength(1);

  await fireEvent.click(item.getByRole("button", { name: "Try again" }));
  expect(await view.findByText("Trying again.")).toBeTruthy();
  await waitFor(() => {
    expect(item.getByText("Waiting.")).toBeTruthy();
  });
  expect(item.queryByRole("button", { name: "Try again" })).toBeNull();
  const sends = reads(fake, `/api/workflows/v1/runs/${runId}/retry`, "POST");
  expect(sends).toHaveLength(1);
  expect(sends[0]?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(sends[0]?.body).toBeUndefined();
  expect(sends[0]?.search.toString()).toBe("");

  fake.runs = [
    {
      ...need(fake.runs[0]),
      status: "succeeded",
      reason: null,
      uncertain: false,
    },
  ];
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(
      within(view.getByRole("listitem")).getByText("Added to the list."),
    ).toBeTruthy();
  });
  expect(view.queryByText("Waiting.")).toBeNull();

  await closeAll();
  const denied = household();
  denied.rules = [rule({ enabled: true })];
  denied.runs = [
    {
      id: `stube:workflows:run:${runId}`,
      rule_id: `stube:workflows:rule:${ruleId}`,
      available: false,
      status: "stopped",
    },
  ];
  const hidden = await openHistory(denied);
  await hidden.view.findByRole("heading", { name: "History" });
  const hiddenLine = await hidden.view.findByRole("listitem");
  const hiddenItem = within(hiddenLine);
  expect(
    hiddenItem.getByText(
      "Stopped because access ended or the rule was turned off.",
    ),
  ).toBeTruthy();
  expect(hiddenLine.querySelector("time")).toBeNull();
  expect(hiddenItem.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(hiddenItem.queryByText("Nothing was added.")).toBeNull();
  expect(
    hidden.view.queryByText(
      "An item that is already on the list is not added twice.",
    ),
  ).toBeNull();
});

test("web_history_words_for_every_status_and_reason", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  const rows: Run[] = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "running",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${thirdRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${fourthRunId}`,
      status: "cancelled",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e54",
      reason: "rule_changed",
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e5c",
      reason: "temporary_failure",
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e55",
      reason: "access_ended",
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e56",
      reason: "interrupted",
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e57",
      reason: "not_accepted",
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e58",
      status: "failed",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e59",
      status: "stopped",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e5a",
      status: "mystery" as Run["status"],
      reason: null,
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e5b",
      status: "failed",
      reason: "mystery" as unknown as NonNullable<Run["reason"]>,
      can_retry: false,
    }),
  ];
  fake.runs = rows;
  const { container, view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await view.findByText("Waiting.");
  for (const words of [
    "Waiting.",
    "Adding now.",
    "Added to the list.",
    "Cancelled because the rule was changed or turned off.",
    "Stopped because access ended or the rule was turned off.",
    "Did not work because of a temporary problem.",
    "Interrupted before it finished.",
    "The list did not accept the item.",
    "Did not finish.",
  ])
    expect(view.getAllByText(words).length).toBeGreaterThan(0);
  for (const raw of [
    "mystery",
    "pending",
    "running",
    "succeeded",
    "cancelled",
    "failed",
    "stopped",
    "rule_changed",
    "access_ended",
    "temporary_failure",
    "interrupted",
    "not_accepted",
  ])
    expect(container.textContent).not.toContain(raw);
});

test("web_history_uncertain_and_nothing_and_no_retry_without_can_retry", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      uncertain: true,
      can_retry: true,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${thirdRunId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${fourthRunId}`,
      status: "running",
      reason: null,
      uncertain: true,
      can_retry: false,
    }),
    run({
      id: "stube:workflows:run:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e54",
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  const items = await view.findAllByRole("listitem");
  expect(items).toHaveLength(5);
  expect(
    within(need(items[0])).getByText("The item may already be on the list."),
  ).toBeTruthy();
  expect(within(need(items[1])).getByText("Nothing was added.")).toBeTruthy();
  expect(within(need(items[2])).queryByText("Nothing was added.")).toBeNull();
  expect(
    within(need(items[2])).queryByText("The item may already be on the list."),
  ).toBeNull();
  expect(
    within(need(items[3])).getByText("The item may already be on the list."),
  ).toBeTruthy();
  expect(within(need(items[3])).queryByText("Nothing was added.")).toBeNull();
  expect(within(need(items[4])).queryByText("Nothing was added.")).toBeNull();
  expect(view.getAllByRole("button", { name: "Try again" })).toHaveLength(1);
  expect(
    view.getAllByText(
      "An item that is already on the list is not added twice.",
    ),
  ).toHaveLength(1);
});

test("web_history_lost_retry_answer_repeats_same_key", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path.endsWith("/retry")) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  expect(
    await view.findByText(
      "Could not confirm. Try again: an item is not added twice.",
    ),
  ).toBeTruthy();
  const button = view.getByRole<HTMLButtonElement>("button", {
    name: "Try again",
  });
  expect(button.hasAttribute("aria-busy")).toBe(false);
  await fireEvent.click(button);
  expect(await view.findByText("Trying again.")).toBeTruthy();
  const sends = reads(fake, `/api/workflows/v1/runs/${runId}/retry`, "POST");
  expect(sends).toHaveLength(2);
  expect(sends[1]?.headers.get("Idempotency-Key")).toBe(
    sends[0]?.headers.get("Idempotency-Key"),
  );
  expect(sends[1]?.body).toBeUndefined();
});

test("web_history_retry_409_reads_run_again", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  fake.before = ({ method, path }) =>
    method === "POST" && path === `/api/workflows/v1/runs/${runId}/retry`
      ? problem(409, "urn:stube:problem:conflict", "Conflict")
      : undefined;
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  fake.runs = [
    {
      ...need(fake.runs[0]),
      reason: "not_accepted",
      uncertain: false,
      can_retry: false,
    },
  ];
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  expect(
    await view.findByText("This can no longer be tried again."),
  ).toBeTruthy();
  expect(reads(fake, `/api/workflows/v1/runs/${runId}`)).toHaveLength(1);
  expect(
    await view.findByText("The list did not accept the item."),
  ).toBeTruthy();
  expect(view.queryByRole("button", { name: "Try again" })).toBeNull();
});

test("web_history_retry_403_reads_run_and_explains", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  fake.before = ({ method, path }) =>
    method === "POST" && path === `/api/workflows/v1/runs/${runId}/retry`
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  fake.runs = [
    {
      ...need(fake.runs[0]),
      status: "stopped",
      reason: "access_ended",
      uncertain: false,
      can_retry: false,
    },
  ];
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  expect(
    await view.findByText(
      "Access to the table or list ended, so this cannot be tried again. Turning the rule off and on again makes it work for later additions.",
    ),
  ).toBeTruthy();
  expect(reads(fake, `/api/workflows/v1/runs/${runId}`)).toHaveLength(1);
  expect(
    await view.findByText(
      "Stopped because access ended or the rule was turned off.",
    ),
  ).toBeTruthy();
});

test("web_history_retry_404_returns_to_list", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  fake.before = ({ method, path }) =>
    method === "POST" && path === `/api/workflows/v1/runs/${runId}/retry`
      ? problem(404, "urn:stube:problem:not-found", "Not found")
      : undefined;
  const { ctx, view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  expect(ctx.calls.navigate).toContainEqual({ path: "/", replace: true });
});

test("web_history_retry_401_clears_everything", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, label: "Secret milk" })];
  fake.runs = [run()];
  fake.before = ({ method, path }) =>
    method === "POST" && path === `/api/workflows/v1/runs/${runId}/retry`
      ? problem(401, "urn:stube:problem:unauthenticated", "Session ended")
      : undefined;
  const { container, view } = await openHistory(fake);
  await view.findByText("Secret milk");
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  expect(await view.findByText("Session ended")).toBeTruthy();
  for (const hidden of [
    "Secret milk",
    "Pantry",
    "Shopping",
    "Did not work",
    "The item may already",
  ])
    expect(container.textContent).not.toContain(hidden);
});

test("web_history_session_end_clears_and_stops_following", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, label: "Secret milk" })];
  fake.runs = [
    run({
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  const { container, ctx, view } = await openHistory(fake);
  await view.findByText("Secret milk");
  const count = () =>
    reads(fake, `/api/workflows/v1/rules/${ruleId}/runs`).length;
  const before = count();
  ctx.window.close();
  await waitFor(() => {
    expect(ctx.signal.aborted).toBe(true);
  });
  expect(container.textContent).not.toContain("Secret milk");
  expect(container.textContent).not.toContain("Pantry");
  expect(container.textContent).not.toContain("Waiting.");
  await new Promise((resolve) => setTimeout(resolve, 2100));
  expect(count()).toBe(before);
});

test("web_history_double_press_sends_one_request", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path }) => {
    if (!held && method === "POST" && path.endsWith("/retry")) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            Response.json({
              ...run(),
              status: "pending",
              reason: null,
              can_retry: false,
            }),
          );
        };
      });
    }
    return undefined;
  };
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  const button = await view.findByRole<HTMLButtonElement>("button", {
    name: "Try again",
  });
  await fireEvent.click(button);
  await waitFor(() => {
    expect(held).toBe(true);
  });
  await fireEvent.click(button);
  release();
  await view.findByText("Trying again.");
  expect(
    reads(fake, `/api/workflows/v1/runs/${runId}/retry`, "POST"),
  ).toHaveLength(1);
});

test("web_history_pages_and_refresh_without_duplicates", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({ id: `stube:workflows:run:${runId}`, can_retry: true }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${thirdRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  fake.runPageLimit = 1;
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more runs" }),
  );
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(2);
  });
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more runs" }),
  );
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(3);
  });
  const button = view.getByRole("button", { name: "Try again" });
  button.focus();
  fake.runs = [
    run({
      id: `stube:workflows:run:${fourthRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    ...fake.runs,
  ];
  fake.resync();
  await waitFor(() => {
    expect(
      view.getAllByRole("listitem").map((one) => one.getAttribute("data-run")),
    ).toEqual([fourthRunId, runId, secondRunId]);
  });
  const items = view.getAllByRole("listitem");
  expect(within(need(items[0])).getByText("Added to the list.")).toBeTruthy();
  expect(
    await view.findByText("Did not work because of a temporary problem."),
  ).toBeTruthy();
  expect(document.activeElement).toBe(
    view.getByRole("button", { name: "Try again" }),
  );
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more runs" }),
  );
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(4);
  });
  const all = view.getAllByRole("listitem");
  expect(all.map((one) => one.getAttribute("data-run"))).toEqual([
    fourthRunId,
    runId,
    secondRunId,
    thirdRunId,
  ]);
  expect(new Set(all.map((one) => one.getAttribute("data-run"))).size).toBe(4);
});

test("web_history_follow_stops_at_30s_and_offers_refresh", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    expect(view.getByRole("heading", { name: "History" })).toBeTruthy();
    expect(view.getByText("Waiting.")).toBeTruthy();
    const count = () =>
      reads(fake, `/api/workflows/v1/rules/${ruleId}/runs`).length;
    const before = count();
    await vi.advanceTimersByTimeAsync(2000);
    expect(count()).toBe(before + 1);
    await vi.advanceTimersByTimeAsync(28000);
    await answered(fake);
    const atLimit = count();
    expect(atLimit).toBeGreaterThan(before + 1);
    expect(view.getByRole("button", { name: "Refresh" })).toBeTruthy();
    await vi.advanceTimersByTimeAsync(10000);
    expect(count()).toBe(atLimit);
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_follow_stops_when_hidden_and_on_unmount", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    expect(view.getByText("Waiting.")).toBeTruthy();
    const count = () =>
      reads(fake, `/api/workflows/v1/rules/${ruleId}/runs`).length;
    const before = count();
    let hidden = true;
    Object.defineProperty(document, "hidden", {
      configurable: true,
      get: () => hidden,
    });
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(10000);
    expect(count()).toBe(before);
    hidden = false;
    delete (document as unknown as Record<string, unknown>)["hidden"];
    document.dispatchEvent(new Event("visibilitychange"));
    await answered(fake);
    const afterVisible = count();
    expect(afterVisible).toBeGreaterThan(before);
    await closeAll();
    const unmounted = count();
    await vi.advanceTimersByTimeAsync(10000);
    expect(count()).toBe(unmounted);
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_late_answers_do_not_restore_lost_access", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, label: "Secret milk" })];
  fake.runs = [run({ uncertain: true })];
  const { container, view } = await openHistory(fake);
  await view.findByText("Secret milk");
  expect(view.getByText("Pantry → Shopping")).toBeTruthy();
  const oldRule = structuredClone(fake.rules[0]);
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path }) => {
    if (
      !held &&
      method === "GET" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(Response.json(oldRule));
        };
      });
    }
    return undefined;
  };
  fake.resync();
  await waitFor(() => {
    expect(held).toBe(true);
  });
  fake.rules = [
    { id: rule().id, revision: 2, enabled: true, available: false },
  ];
  fake.runs = [
    { id: run().id, rule_id: rule().id, available: false, status: "stopped" },
  ];
  fake.resync();
  await view.findByText(
    "You can no longer see the table or list of this rule.",
  );
  expect(
    await view.findByText(
      "Stopped because access ended or the rule was turned off.",
    ),
  ).toBeTruthy();
  release();
  await new Promise((resolve) => setTimeout(resolve, 30));
  for (const hidden of [
    "Secret milk",
    "Pantry",
    "Shopping",
    "Did not work",
    "The item may already",
    "Try again",
  ]) {
    if (hidden === "Try again")
      expect(view.queryByRole("button", { name: hidden })).toBeNull();
    else expect(container.textContent).not.toContain(hidden);
  }
  expect(container.querySelector("time")).toBeNull();

  const again = household();
  again.rules = [rule({ enabled: true, label: "Secret milk" })];
  again.runs = [run()];
  let heldRetry = false;
  let releaseRetry!: () => void;
  again.after = ({ method, path }) => {
    if (!heldRetry && method === "POST" && path.endsWith("/retry")) {
      heldRetry = true;
      return new Promise<Response>((resolve) => {
        releaseRetry = () => {
          resolve(
            Response.json({
              ...run(),
              status: "pending",
              reason: null,
              can_retry: false,
            }),
          );
        };
      });
    }
    return undefined;
  };
  const late = await openHistory(again);
  await late.view.findByText("Secret milk");
  await fireEvent.click(
    await late.view.findByRole("button", { name: "Try again" }),
  );
  await waitFor(() => {
    expect(heldRetry).toBe(true);
  });
  again.rules = [
    { id: rule().id, revision: 2, enabled: true, available: false },
  ];
  again.runs = [
    { id: run().id, rule_id: rule().id, available: false, status: "stopped" },
  ];
  again.resync();
  await late.view.findByText(
    "You can no longer see the table or list of this rule.",
  );
  releaseRetry();
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(late.container.textContent).not.toContain("Secret milk");
  expect(late.container.textContent).not.toContain("Waiting.");
  expect(late.container.querySelector("time")).toBeNull();
});

test("web_history_focus_from_menu_back_and_after_retry", async () => {
  const fake = household();
  fake.rules = [
    rule({ enabled: true }),
    rule({ id: `stube:workflows:rule:${secondRuleId}`, label: "Bread" }),
  ];
  fake.runs = [run()];
  const list = await open(fake, "/");
  await list.view.findByRole("heading", { name: "Workflows" });
  await fireEvent.click(
    await list.view.findByRole("button", { name: "More actions for Milk" }),
  );
  await fireEvent.click(
    await list.view.findByRole("menuitem", { name: "History" }),
  );
  const heading = await list.view.findByRole("heading", { name: "History" });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  await fireEvent.click(
    await list.view.findByRole("button", { name: "Try again" }),
  );
  await list.view.findByText("Trying again.");
  await waitFor(() => {
    const active = document.activeElement;
    expect(active?.tagName).toBe("LI");
    expect(active?.textContent).toContain("Waiting.");
  });
  await fireEvent.click(list.view.getByRole("button", { name: "Back" }));
  await list.view.findByRole("heading", { name: "Workflows" });
  await waitFor(() => {
    expect(document.activeElement).toBe(
      list.view.getByRole("button", { name: "More actions for Milk" }),
    );
  });
});

test("web_history_unknown_rule_returns_to_list", async () => {
  const fake = household();
  fake.rules = [rule()];
  const missing = await openHistory(fake, {
    id: "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e7e99",
  });
  await missing.view.findByRole("heading", { name: "Workflows" });
  expect(
    await missing.view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  await closeAll();
  const invalid = await openHistory(household(), { id: "not-a-uuid" });
  await invalid.view.findByRole("heading", { name: "Workflows" });
  expect(
    await invalid.view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
});

test("web_history_empty_page", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [];
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  expect(
    await view.findByRole("heading", { name: "Nothing yet." }),
  ).toBeTruthy();
  expect(
    await view.findByText("Each time this rule adds an item, it shows here."),
  ).toBeTruthy();
});

test("web_history_loading_error_and_more_retry", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({ id: `stube:workflows:run:${runId}` }),
    run({ id: `stube:workflows:run:${secondRunId}`, can_retry: false }),
  ];
  fake.runPageLimit = 1;
  let failMore = true;
  fake.before = ({ method, path, search }) => {
    if (
      method === "GET" &&
      path === `/api/workflows/v1/rules/${ruleId}/runs` &&
      search.get("cursor") === "1" &&
      failMore
    ) {
      failMore = false;
      return problem(500, "urn:stube:problem:internal", "Server down");
    }
    return undefined;
  };
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more runs" }),
  );
  expect(await view.findByText("That did not work.")).toBeTruthy();
  const retries = view.getAllByRole("button", { name: "Try again" });
  await fireEvent.click(need(retries.at(-1)));
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(2);
  });
});

test("web_history_german_and_formal", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run()];
  const { view } = await openHistory(fake, { locale: "de" });
  expect(await view.findByRole("heading", { name: "Verlauf" })).toBeTruthy();
  expect(
    await view.findByText(
      "Wegen eines vorübergehenden Problems hat es nicht geklappt.",
    ),
  ).toBeTruthy();
  expect(await view.findByRole("button", { name: "Zurück" })).toBeTruthy();
  expect(sayingDu(de)).not.toBeNull();
  await closeAll();

  const formal = household();
  formal.rules = [
    { id: rule().id, revision: 2, enabled: true, available: false },
  ];
  formal.runs = [
    { id: run().id, rule_id: rule().id, available: false, status: "stopped" },
  ];
  const opened = await openHistory(formal, { locale: "de-x-formal" });
  expect(
    await opened.view.findByRole("heading", { name: "Verlauf" }),
  ).toBeTruthy();
  expect(
    await opened.view.findByText(
      "Sie können die Tabelle oder Liste dieser Regel nicht mehr sehen.",
    ),
  ).toBeTruthy();
  expect(
    await opened.view.findByText(
      "Gestoppt, weil der Zugriff beendet oder die Regel ausgeschaltet wurde.",
    ),
  ).toBeTruthy();
  expect(sayingDu(deFormal)).toBeNull();
});

test("web_history_axe_and_keyboard", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run(),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  const { container, view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const menu = await view.findByRole("button", {
    name: "More actions for Milk",
  });
  menu.focus();
  await userEvent.keyboard("{Enter}");
  await userEvent.keyboard("{ArrowDown}");
  await userEvent.keyboard("{Enter}");
  const heading = await view.findByRole("heading", { name: "History" });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  expect(await axeViolations(container)).toEqual([]);
  await userEvent.keyboard("{Tab}");
  await userEvent.keyboard("{Enter}");
  await view.findByText("Trying again.");
  expect(await axeViolations(container)).toEqual([]);
  expect(
    fake.sent.some(
      ({ method, path }) => method === "POST" && path.endsWith("/retry"),
    ),
  ).toBe(true);
});

const runsPath = (id = ruleId) => `/api/workflows/v1/rules/${id}/runs`;
const rulePath = (id = ruleId) => `/api/workflows/v1/rules/${id}`;

test("web_history_fix_1_stale_read_after_retry", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run({ id: `stube:workflows:run:${runId}` })];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    const oldFailed = structuredClone(need(fake.runs[0]));
    expect(
      view.getByText("Did not work because of a temporary problem."),
    ).toBeTruthy();
    let held = false;
    let release!: () => void;
    fake.after = ({ method, path, search }) => {
      if (
        !held &&
        method === "GET" &&
        path === runsPath() &&
        search.get("cursor") === null
      ) {
        held = true;
        return new Promise<Response>((resolve) => {
          release = () => {
            resolve(Response.json({ items: [oldFailed], next_cursor: null }));
          };
        });
      }
      return undefined;
    };
    fake.resync();
    await vi.waitFor(
      () => {
        expect(held).toBe(true);
      },
      { interval: 1 },
    );
    await fireEvent.click(view.getByRole("button", { name: "Try again" }));
    await vi.waitFor(
      () => {
        expect(view.getByText("Trying again.")).toBeTruthy();
        expect(view.getByText("Waiting.")).toBeTruthy();
      },
      { interval: 1 },
    );
    expect(view.getByText("Trying again.")).toBeTruthy();
    expect(view.getByText("Waiting.")).toBeTruthy();
    release();
    await answered(fake);
    expect(view.getByText("Waiting.")).toBeTruthy();
    expect(
      view.queryByText("Did not work because of a temporary problem."),
    ).toBeNull();
    const status = view.getByRole("status");
    expect(status.textContent).not.toContain("Did not work");
    fake.runs = [
      {
        ...need(fake.runs[0]),
        status: "succeeded",
        reason: null,
        uncertain: false,
      },
    ];
    await vi.advanceTimersByTimeAsync(2000);
    await answered(fake);
    await waitFor(() => {
      expect(
        within(view.getAllByRole("listitem")[0] ?? document.body).getByText(
          "Added to the list.",
        ),
      ).toBeTruthy();
    });
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_2_follow_waits_for_slow_answer", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    expect(view.getByText("Waiting.")).toBeTruthy();
    fake.runs = [
      {
        ...need(fake.runs[0]),
        status: "running",
        reason: null,
        uncertain: false,
      },
    ];
    let slow = false;
    let calls = 0;
    fake.before = ({ method, path, search }) => {
      if (
        slow &&
        method === "GET" &&
        path === runsPath() &&
        search.get("cursor") === null
      ) {
        calls++;
        return new Promise<Response>((resolve) => {
          setTimeout(() => {
            resolve(
              Response.json({
                items: structuredClone(fake.runs),
                next_cursor: null,
              }),
            );
          }, 3000);
        });
      }
      return undefined;
    };
    slow = true;
    await vi.advanceTimersByTimeAsync(2000);
    expect(calls).toBe(1);
    await vi.advanceTimersByTimeAsync(2000);
    expect(calls).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(view.getByText("Adding now.")).toBeTruthy();
    expect(calls).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls).toBe(2);
    slow = false;
    await vi.advanceTimersByTimeAsync(3000);
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_3_follow_and_load_more_merge", async () => {
  const fake = household();
  fake.runPageLimit = 1;
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    const older = structuredClone(need(fake.runs[1]));
    let heldMore = false;
    let releaseMore!: () => void;
    fake.before = ({ method, path, search }) => {
      if (
        !heldMore &&
        method === "GET" &&
        path === runsPath() &&
        search.get("cursor") === "1"
      ) {
        heldMore = true;
        return new Promise<Response>((resolve) => {
          releaseMore = () => {
            resolve(Response.json({ items: [older], next_cursor: null }));
          };
        });
      }
      return undefined;
    };
    await fireEvent.click(view.getByRole("button", { name: "Load more runs" }));
    expect(heldMore).toBe(true);
    fake.runs = [
      { ...need(fake.runs[0]), status: "running", reason: null },
      need(fake.runs[1]),
    ];
    const followReads = () =>
      fake.sent.filter(
        ({ method, path, search }) =>
          method === "GET" &&
          path === runsPath() &&
          search.get("cursor") === null,
      ).length;
    const beforeFollow = followReads();
    await vi.advanceTimersByTimeAsync(2000);
    expect(followReads()).toBe(beforeFollow);
    expect(view.getByText("Waiting.")).toBeTruthy();
    expect(view.getAllByRole("listitem")).toHaveLength(1);
    releaseMore();
    await answered(fake);
    expect(view.getAllByRole("listitem")).toHaveLength(2);
    expect(view.getByText("Added to the list.")).toBeTruthy();
    await vi.advanceTimersByTimeAsync(2000);
    await answered(fake);
    expect(followReads()).toBeGreaterThan(beforeFollow);
    expect(view.getByText("Adding now.")).toBeTruthy();
    expect(view.getAllByRole("listitem")).toHaveLength(2);
    expect(
      new Set(
        view
          .getAllByRole("listitem")
          .map((one) => one.getAttribute("data-run")),
      ).size,
    ).toBe(2);
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_4_follow_reads_only_rule_and_first_page", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    expect(view.getByText("Waiting.")).toBeTruthy();
    const count = (path: string) =>
      fake.sent.filter((call) => call.method === "GET" && call.path === path)
        .length;
    const tables = count("/api/tables/v1/tables");
    const lists = count("/api/tasks/v1/lists");
    const rule = count(rulePath());
    const runs = count(runsPath());
    await vi.advanceTimersByTimeAsync(2000);
    expect(count("/api/tables/v1/tables")).toBe(tables);
    expect(count("/api/tasks/v1/lists")).toBe(lists);
    expect(count(rulePath())).toBeGreaterThan(rule);
    expect(count(runsPath())).toBeGreaterThan(runs);
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_5_follows_live_run_outside_first_page", async () => {
  const fake = household();
  fake.runPageLimit = 1;
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "failed",
      reason: "temporary_failure",
      uncertain: true,
      can_retry: true,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { container, view } = await openHistory(fake);
    await answered(fake);
    await fireEvent.click(view.getByRole("button", { name: "Load more runs" }));
    await answered(fake);
    const older = () =>
      need(
        container.querySelector<HTMLElement>(`[data-run="${secondRunId}"]`) ??
          undefined,
      );
    await fireEvent.click(
      within(older()).getByRole("button", { name: "Try again" }),
    );
    await answered(fake);
    expect(view.getByText("Trying again.")).toBeTruthy();
    expect(within(older()).getByText("Waiting.")).toBeTruthy();
    fake.runs = [
      need(fake.runs[0]),
      {
        ...need(fake.runs[1]),
        status: "succeeded",
        reason: null,
        uncertain: false,
        can_retry: false,
      },
    ];
    const details = () =>
      fake.sent.filter(
        ({ method, path }) =>
          method === "GET" && path === `/api/workflows/v1/runs/${secondRunId}`,
      ).length;
    const beforeDetails = details();
    await vi.advanceTimersByTimeAsync(2000);
    expect(details()).toBe(beforeDetails + 1);
    expect(within(older()).getByText("Added to the list.")).toBeTruthy();
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_6_refresh_updates_older_pages", async () => {
  const fake = household();
  fake.runPageLimit = 1;
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "failed",
      reason: "temporary_failure",
      uncertain: true,
      can_retry: true,
    }),
  ];
  const { container, view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more runs" }),
  );
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(2);
  });
  const older = () =>
    need(
      container.querySelector<HTMLElement>(`[data-run="${secondRunId}"]`) ??
        undefined,
    );
  expect(
    within(older()).getByText("Did not work because of a temporary problem."),
  ).toBeTruthy();
  expect(older().querySelector("time")).not.toBeNull();
  fake.runs = [
    need(fake.runs[0]),
    {
      id: `stube:workflows:run:${secondRunId}`,
      rule_id: `stube:workflows:rule:${ruleId}`,
      available: false,
      status: "stopped",
    },
  ];
  const cursorReads = () =>
    fake.sent.filter(
      ({ method, path, search }) =>
        method === "GET" && path === runsPath() && search.get("cursor") === "1",
    ).length;
  expect(cursorReads()).toBe(1);
  fake.resync();
  await waitFor(() => {
    expect(
      within(older()).getByText(
        "Stopped because access ended or the rule was turned off.",
      ),
    ).toBeTruthy();
  });
  expect(cursorReads()).toBe(2);
  expect(older().querySelector("time")).toBeNull();
  expect(
    within(older()).queryByRole("button", { name: "Try again" }),
  ).toBeNull();
  expect(view.getByText("Pantry → Shopping")).toBeTruthy();
});

test("web_history_fix_6_lost_rule_access_during_follow_hides_older_pages", async () => {
  const fake = household();
  fake.runPageLimit = 1;
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { container, view } = await openHistory(fake);
    await answered(fake);
    await fireEvent.click(view.getByRole("button", { name: "Load more runs" }));
    await answered(fake);
    expect(view.getAllByRole("listitem")).toHaveLength(2);
    const older = need(
      container.querySelector<HTMLElement>(`[data-run="${secondRunId}"]`) ??
        undefined,
    );
    expect(within(older).getByText("Added to the list.")).toBeTruthy();
    fake.rules = [
      { id: rule().id, revision: 2, enabled: true, available: false },
    ];
    fake.runs = [
      {
        id: `stube:workflows:run:${runId}`,
        rule_id: `stube:workflows:rule:${ruleId}`,
        available: false,
        status: "stopped",
      },
      {
        id: `stube:workflows:run:${secondRunId}`,
        rule_id: `stube:workflows:rule:${ruleId}`,
        available: false,
        status: "stopped",
      },
    ];
    await vi.advanceTimersByTimeAsync(2000);
    await answered(fake);
    expect(
      within(older).getByText(
        "Stopped because access ended or the rule was turned off.",
      ),
    ).toBeTruthy();
    expect(older.querySelector("time")).toBeNull();
    expect(
      view.getByText("You can no longer see the table or list of this rule."),
    ).toBeTruthy();
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_7_follow_failures_wait_for_30s_without_toast", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { ctx, view } = await openHistory(fake);
    await answered(fake);
    expect(view.getByText("Waiting.")).toBeTruthy();
    fake.before = ({ method, path }) =>
      method === "GET" && [rulePath(), runsPath()].includes(path)
        ? problem(500, "urn:stube:problem:internal", "Server down")
        : undefined;
    await vi.advanceTimersByTimeAsync(30000);
    await answered(fake);
    expect(ctx.calls.toast).toEqual([]);
    expect(view.getByRole("button", { name: "Refresh" })).toBeTruthy();
    expect(view.getByText("The state could not be read.")).toBeTruthy();
    expect(view.queryByText("Server down")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_fix_7_follow_denials_act_at_once", async () => {
  for (const status of [401, 403, 404] as const) {
    const fake = household();
    fake.rules = [rule({ enabled: true, label: "Secret milk" })];
    fake.runs = [
      run({
        id: `stube:workflows:run:${runId}`,
        status: "pending",
        reason: null,
        uncertain: false,
        can_retry: false,
      }),
    ];
    vi.useFakeTimers();
    try {
      const { container, view } = await openHistory(fake);
      await answered(fake);
      fake.before = ({ method, path }) =>
        method === "GET" && path === runsPath()
          ? problem(
              status,
              status === 401
                ? "urn:stube:problem:unauthenticated"
                : status === 404
                  ? "urn:stube:problem:not-found"
                  : "urn:stube:problem:forbidden",
              status === 401 ? "Session ended" : "No access",
            )
          : undefined;
      await vi.advanceTimersByTimeAsync(2000);
      await answered(fake);
      if (status === 401) {
        expect(view.getByText("Session ended")).toBeTruthy();
        expect(container.textContent).not.toContain("Secret milk");
      } else {
        expect(view.getByRole("heading", { name: "Workflows" })).toBeTruthy();
        expect(
          await view.findByText(
            "You can no longer see the table or list of this rule.",
          ),
        ).toBeTruthy();
      }
    } finally {
      vi.useRealTimers();
      await closeAll();
    }
  }
});

test("web_history_fix_8_retry_after_30s_follows_again", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({
      id: `stube:workflows:run:${runId}`,
      status: "pending",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "failed",
      reason: "temporary_failure",
      uncertain: true,
      can_retry: true,
    }),
  ];
  vi.useFakeTimers();
  try {
    const { view } = await openHistory(fake);
    await answered(fake);
    await vi.advanceTimersByTimeAsync(30000);
    await answered(fake);
    expect(view.getByRole("button", { name: "Refresh" })).toBeTruthy();
    const followReads = () =>
      fake.sent.filter(
        ({ method, path, search }) =>
          method === "GET" &&
          path === runsPath() &&
          search.get("cursor") === null,
      ).length;
    const before = followReads();
    await fireEvent.click(view.getByRole("button", { name: "Try again" }));
    // `answered` can be done before the request has started.
    await vi.waitFor(
      () => {
        expect(view.queryByRole("button", { name: "Refresh" })).toBeNull();
      },
      { interval: 1 },
    );
    await vi.advanceTimersByTimeAsync(2000);
    await answered(fake);
    expect(followReads()).toBeGreaterThan(before);
  } finally {
    vi.useRealTimers();
  }
});

test("web_history_appearance_icon_time_under_words_and_empty_description", async () => {
  const empty = household();
  empty.rules = [rule({ enabled: true })];
  empty.runs = [];
  const opened = await openHistory(empty);
  await opened.view.findByRole("heading", { name: "History" });
  expect(
    await opened.view.findByRole("heading", { name: "Nothing yet." }),
  ).toBeTruthy();
  expect(
    await opened.view.findByText(
      "Each time this rule adds an item, it shows here.",
    ),
  ).toBeTruthy();
  await closeAll();

  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [
    run({ id: `stube:workflows:run:${runId}` }),
    run({
      id: `stube:workflows:run:${secondRunId}`,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    }),
  ];
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await view.findByText("Did not work because of a temporary problem.");
  const lines = view.getAllByRole("listitem");
  const failed = need(
    lines.find((one) => one.textContent.includes("Did not work")),
  );
  const succeeded = need(
    lines.find((one) => one.textContent.includes("Added to the list.")),
  );
  expect(failed.querySelector("svg")).not.toBeNull();
  expect(succeeded.querySelector("svg")).toBeNull();
  const failedText = need(
    failed.querySelector<HTMLElement>(".run-text") ?? undefined,
  );
  const succeededText = need(
    succeeded.querySelector<HTMLElement>(".run-text") ?? undefined,
  );
  expect(failedText.querySelector("time")).not.toBeNull();
  expect(succeededText.querySelector("time")).not.toBeNull();
});

test("web_history_german_appearance", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [];
  const { view } = await openHistory(fake, { locale: "de" });
  expect(await view.findByRole("heading", { name: "Verlauf" })).toBeTruthy();
  expect(
    await view.findByRole("heading", { name: "Noch nichts." }),
  ).toBeTruthy();
  expect(
    await view.findByText(
      "Jedes Mal, wenn diese Regel einen Artikel hinzufügt, erscheint es hier.",
    ),
  ).toBeTruthy();
});

test("web_history_refresh_failure_before_first_list_shows_problem", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run({ id: `stube:workflows:run:${runId}` })];
  let openStarted = false;
  let releaseOpen!: () => void;
  fake.before = ({ method, path }) => {
    if (!openStarted && method === "GET" && path === runsPath()) {
      openStarted = true;
      return new Promise<Response>((resolve) => {
        releaseOpen = () => {
          resolve(
            Response.json({
              items: structuredClone(fake.runs),
              next_cursor: null,
            }),
          );
        };
      });
    }
    return undefined;
  };
  const { view } = await openHistory(fake);
  await waitFor(() => {
    expect(openStarted).toBe(true);
  });
  fake.before = ({ method, path }) =>
    method === "GET" && [rulePath(), runsPath()].includes(path)
      ? problem(500, "urn:stube:problem:internal", "Server down")
      : undefined;
  fake.resync();
  expect(await view.findByText("Server down")).toBeTruthy();
  expect(view.getByRole("button", { name: "Try again" })).toBeTruthy();
  expect(view.queryByRole("progressbar")).toBeNull();
  releaseOpen();
  fake.before = undefined;
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  expect(await view.findByText("Milk")).toBeTruthy();
});

test("web_history_refresh_announces_retry_outcome", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true })];
  fake.runs = [run({ id: `stube:workflows:run:${runId}` })];
  const { view } = await openHistory(fake);
  await view.findByRole("heading", { name: "History" });
  await fireEvent.click(await view.findByRole("button", { name: "Try again" }));
  expect(await view.findByText("Trying again.")).toBeTruthy();
  await view.findByText("Waiting.");
  fake.runs = [
    {
      ...need(fake.runs[0]),
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
    },
  ];
  fake.resync();
  await waitFor(() => {
    expect(
      within(view.getByRole("listitem")).getByText("Added to the list."),
    ).toBeTruthy();
  });
  await waitFor(() => {
    expect(view.getByRole("status").textContent.trim()).toBe(
      "Added to the list.",
    );
  });
  expect(view.queryByText("Trying again.")).toBeNull();
});
