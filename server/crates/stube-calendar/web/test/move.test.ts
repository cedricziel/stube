/// <reference types="vite/client" />
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, test, expect } from "vitest";
import original from "../../../../../docs/calendar/pickup.ics?raw";
import Root from "../src/Root.svelte";

afterEach(cleanup);

async function move(status = 200, older = false, gap = false) {
  const ctx = createTestContext();
  let ical = original;
  const reads: string[] = [];
  let revision: string | null = null;
  function fetch(path: string, init?: RequestInit) {
    if (init?.method !== "PUT") reads.push(path);
    if (path.endsWith("/events"))
      return Promise.resolve(
        Response.json({
          ids: Array.from(
            { length: older ? 11 : 1 },
            (_, i) =>
              "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b" +
              String(i).padStart(2, "0"),
          ),
        }),
      );
    if (init?.method === "PUT") {
      revision = new Headers(init.headers).get("If-Match");
      if (status !== 200)
        return Promise.resolve(
          Response.json(
            { title: "Refresh required" },
            { status, headers: { "Content-Type": "application/problem+json" } },
          ),
        );
      ical = (JSON.parse(init.body as string) as { ical: string }).ical;
    }
    return Promise.resolve(
      Response.json({
        ical: path.endsWith("00")
          ? ical
          : original.replace("Practice pickup", "Other"),
        etag: '"initial"',
      }),
    );
  }
  const view = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  if (older) await fireEvent.click(await view.findByText("Older series"));
  const actions = await view.findAllByRole("button", {
    name: /Move Practice pickup/,
  });
  const middle = actions[1];
  if (!middle) throw new Error("Missing middle occurrence");
  await fireEvent.click(middle);
  await view.findByText(/Europe\/Berlin/);
  if (older) {
    const current = reads.at(-1);
    reads.length = 0;
    await fireEvent(document, new Event("visibilitychange"));
    await waitFor(() => {
      expect(reads[1]).toBe(current);
    });
  }
  for (const [label, value] of [
    ["Start (HH:MM)", gap ? "02:30" : "11:00"],
    ["End (HH:MM)", gap ? "03:15" : "11:30"],
  ] as const) {
    await fireEvent.input(view.getByLabelText(label), { target: { value } });
  }
  await fireEvent.click(view.getByText("Move this occurrence"));
  return { view, ical, revision };
}

test("moves only the selected pickup", async () => {
  const { view, ical, revision } = await move();
  await view.findByText("Moved");
  expect(revision).toBe('"initial"');
  expect(ical).toContain("RECURRENCE-ID;TZID=Europe/Berlin:20270328T090000");
  expect(ical).toContain("UID:pickup@example.invalid");
  expect(
    Array.from(view.container.querySelectorAll("time"), (t) => t.dateTime),
  ).toEqual([
    "2027-03-21T08:00:00.000Z",
    "2027-03-28T09:00:00.000Z",
    "2027-04-04T07:00:00.000Z",
  ]);
  expect(
    view.getAllByRole("button", { name: /Move Practice pickup/ }),
  ).toHaveLength(1);
});

test.each([403, 412])(
  "cannot replace a denied or newer version (%s)",
  async (status) => {
    const { view, ical } = await move(status);
    await view.findByText("Refresh required");
    expect(ical).toBe(original);
    expect(view.queryByText("Practice pickup")).toBeNull();
    expect(view.queryByText("Retry save")).toBeNull();
  },
);

test("an older series remains visible after moving", async () => {
  const { view } = await move(200, true);
  await view.findByText("Moved");
  expect(view.getAllByText("Practice pickup")).toHaveLength(3);
});

test("a clock change cannot reverse the moved occurrence", async () => {
  const { view, ical, revision } = await move(200, false, true);
  expect(revision).toBeNull();
  expect(ical).toBe(original);
  await view.findByText(/clock change/);
});
