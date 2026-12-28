import { cleanup, fireEvent } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { events, Fake, occurrence } from "./fake.ts";

afterEach(cleanup);

/** Answers each save with the next status; 0 loses the connection. */
function calendar(...answers: number[]) {
  const fake = new Fake();
  fake.event = () => {
    const status = answers.shift() ?? 200;
    if (!status) throw new Error("Lost response");
    if (status !== 200) return Fake.problem(status, "Access revoked");
    fake.days = [
      occurrence(
        "Art, music; games",
        "2027-03-21T08:00:00Z",
        "2027-03-21T08:30:00Z",
        { repeats: true },
      ),
    ];
    return Response.json({ etag: '"revision"' });
  };
  const view = fake.open();
  async function create(gap = false) {
    await fireEvent.click(await view.findByText("New event"));
    for (const [label, value] of Object.entries({
      Title: "Art, music; games",
      Date: gap ? "2027-03-28" : "2027-03-21",
      "Start (HH:MM)": gap ? "02:30" : "09:00",
      "End (HH:MM)": gap ? "03:15" : "09:30",
      Occurrences: "3",
    }))
      await fireEvent.input(view.getByLabelText(label), { target: { value } });
    await fireEvent.click(view.getByRole("combobox"));
    await fireEvent.click(view.getByRole("option", { name: "Europe/Berlin" }));
    await fireEvent.click(view.getByText("Share with household"));
  }
  return { fake, view, create };
}

test("retries the same shared series and shows its day", async () => {
  const { fake, view, create } = calendar(0);
  await create();
  await fireEvent.click(await view.findByText("Retry save"));
  await view.findByText("Art, music; games", { selector: "strong" });
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
    "March 2027",
  );
  expect(fake.sent).toHaveLength(2);
  expect(fake.sent[1]).toEqual(fake.sent[0]);
  const [first] = fake.sent;
  expect(first?.path).toMatch(
    new RegExp(
      `^${events}/[\\da-f]{8}-[\\da-f]{4}-7[\\da-f]{3}-[89ab][\\da-f]{3}-[\\da-f]{12}$`,
    ),
  );
  expect(new Headers(first?.init.headers).get("Idempotency-Key")).toBeTruthy();
  expect(first?.init.body).toContain(
    "DTSTART;TZID=Europe/Berlin:20270321T090000",
  );
});

test("starts a new event on the chosen day", async () => {
  const { view } = calendar();
  await fireEvent.click(
    await view.findByRole("button", { name: "Next month" }),
  );
  const chosen = view.getByRole("gridcell", { selected: true });
  const day = chosen.textContent.trim().padStart(2, "0");
  await fireEvent.click(view.getByText("New event"));
  expect(view.getByLabelText("Date")).toHaveProperty(
    "value",
    expect.stringMatching(new RegExp(`-${day}$`)),
  );
  await fireEvent.click(view.getByText("Cancel"));
  expect(view.getByRole("grid")).toBeTruthy();
});

test("denied creation clears the draft", async () => {
  const { view, create } = calendar(403);
  await create();
  await view.findByText("Access revoked");
  expect(view.queryByDisplayValue("Art, music; games")).toBeNull();
  expect(view.queryByText("Retry save")).toBeNull();
});

test("a clock change cannot reverse the series duration", async () => {
  const { fake, view, create } = calendar();
  await create(true);
  expect(fake.sent).toHaveLength(0);
  await view.findByText(/clock change/);
  expect(view.getByDisplayValue("Art, music; games")).toBeTruthy();
});
