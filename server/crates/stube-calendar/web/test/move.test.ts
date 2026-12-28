/// <reference types="vite/client" />
import { cleanup, fireEvent } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import pickup from "../../../../../docs/calendar/pickup.ics?raw";
import birthday from "../../../../../docs/calendar/samples/birthday.ics?raw";
import { events, Fake, id, occurrence } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-28T12:00:00") });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const day = (from: string, to: string, changed = false) =>
  occurrence("Practice pickup", from, to, { repeats: true, changed });

async function open(status = 200, ical = pickup) {
  const fake = new Fake();
  fake.days = [day("2027-03-28T07:00:00Z", "2027-03-28T07:30:00Z")];
  fake.event = (path, init) => {
    expect(path).toBe(events + "/" + id);
    if (init?.method !== "PUT") return Response.json({ ical, etag: '"tag"' });
    if (status !== 200) return Fake.problem(status, "Refresh required");
    fake.days = [day("2027-03-28T09:00:00Z", "2027-03-28T09:30:00Z", true)];
    return Response.json({ etag: '"next"' });
  };
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: /^Move Practice pickup/ }),
  );
  async function move(start = "11:00", end = "11:30") {
    await view.findByText(/Europe\/Berlin/);
    for (const [label, value] of [
      ["Start (HH:MM)", start],
      ["End (HH:MM)", end],
    ] as const)
      await fireEvent.input(view.getByLabelText(label), { target: { value } });
    await fireEvent.click(view.getByText("Move this occurrence"));
  }
  return { fake, view, move };
}

test("moves only the selected pickup", async () => {
  const { fake, view, move } = await open();
  await move();
  await view.findByText("Changed");
  const [sent] = fake.sent;
  expect(new Headers(sent?.init.headers).get("If-Match")).toBe('"tag"');
  expect(sent?.init.body).toContain(
    "RECURRENCE-ID;TZID=Europe/Berlin:20270328T090000",
  );
  expect(sent?.init.body).toContain(
    "DTSTART;TZID=Europe/Berlin:20270328T110000",
  );
  expect(sent?.init.body).toContain("UID:pickup@example.invalid");
});

test.each([403, 412])(
  "cannot replace a denied or newer version (%s)",
  async (status) => {
    const { view, move } = await open(status);
    await move();
    await view.findByText("Refresh required");
    expect(view.queryByText("Practice pickup")).toBeNull();
    expect(view.queryByText("Retry save")).toBeNull();
  },
);

test("a clock change cannot reverse the moved occurrence", async () => {
  const { fake, view, move } = await open();
  await move("02:30", "03:15");
  await view.findByText(/clock change/);
  expect(fake.sent).toHaveLength(0);
});

test.each([
  ["it repeats in another way", birthday],
  [
    "its zone is not defined",
    pickup
      .replace(/BEGIN:VTIMEZONE[^]*END:VTIMEZONE\r\n/, "")
      .replaceAll("Europe/Berlin", "Europe/London"),
  ],
])("says so when the page cannot move an event because %s", async (_, ical) => {
  const { view } = await open(200, ical);
  expect((await view.findByRole("alert")).textContent).toContain(
    "Change it on your phone",
  );
  expect(
    view.getByText("Practice pickup", { selector: "strong" }),
  ).toBeTruthy();
});
