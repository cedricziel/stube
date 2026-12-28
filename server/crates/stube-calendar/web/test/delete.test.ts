import { cleanup, fireEvent } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { events, Fake, id, occurrence } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-21T12:00:00") });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

/** Answers each deletion with the next status; 0 loses the connection. */
async function open(...answers: number[]) {
  const fake = new Fake();
  fake.days = [
    occurrence(
      "Practice pickup",
      "2027-03-21T09:00:00",
      "2027-03-21T09:30:00",
      { repeats: true, etag: '"current"' },
    ),
  ];
  fake.event = () => {
    const status = answers.shift() ?? 204;
    if (!status) throw new Error("Lost connection");
    if (status !== 204) return Fake.problem(status, "Refused");
    fake.days = [];
    return new Response(null, { status });
  };
  const view = fake.open();
  const ask = async () =>
    fireEvent.click(
      await view.findByRole("button", { name: /^Delete Practice pickup/ }),
    );
  await ask();
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("all its days");
  const confirm = () =>
    fireEvent.click(view.getByRole("button", { name: "Delete event" }));
  const shown = () =>
    view.queryByText("Practice pickup", { selector: "strong" }) !== null;
  return { view, fake, ask, confirm, shown };
}

test("asks before deleting and restores the list on failure", async () => {
  const { view, fake, ask, confirm, shown } = await open(0, 204);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  expect(fake.sent).toHaveLength(0);
  expect(shown()).toBe(true);

  await ask();
  await confirm();
  expect((await view.findByRole("alert")).textContent).toContain("Try again");
  expect(shown()).toBe(true);

  await confirm();
  await view.findByText("No events on this day");
  expect(shown()).toBe(false);
  expect(fake.sent).toHaveLength(2);
  const [first, second] = fake.sent.map(({ path, init }) => {
    expect(path).toBe(events + "/" + id);
    return new Headers(init.headers);
  });
  expect(first?.get("If-Match")).toBe('"current"');
  expect(first?.get("Idempotency-Key")).toBeTruthy();
  expect(second?.get("Idempotency-Key")).toBe(first?.get("Idempotency-Key"));
});

test("keeps an event that someone changed in the meantime", async () => {
  const { view, confirm, shown } = await open(412);
  await confirm();
  await view.findByText(/was changed in the meantime/);
  expect(shown()).toBe(true);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("denied deletion clears the calendar", async () => {
  const { view, confirm, shown } = await open(403);
  await confirm();
  await view.findByText("Refused");
  expect(shown()).toBe(false);
});
