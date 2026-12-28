import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { calendar, events, Fake, occurrence } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

/** Opens the form. Answers each save with the next one; 0 loses the connection. */
async function open(...answers: (number | Response)[]) {
  const fake = new Fake();
  fake.event = () => {
    const answer = answers.shift() ?? 201;
    if (!answer) throw new Error("Lost response");
    if (answer instanceof Response) return answer;
    if (answer !== 201) return Fake.problem(answer, "Refused");
    fake.days = [
      occurrence("Choir", "2027-03-17T19:30:00", "2027-03-17T21:00:00"),
    ];
    return Response.json({ etag: '"new"' }, { status: 201 });
  };
  const view = fake.open();
  const start = async () => {
    await fireEvent.click(await view.findByText("New event"));
    await view.findByRole("form", { name: "New event" });
  };
  await start();
  const type = (label: string, value: string) =>
    fireEvent.input(view.getByLabelText(label), { target: { value } });
  const pick = async (label: string, option: string) => {
    await fireEvent.click(view.getByRole("combobox", { name: label }));
    await fireEvent.click(view.getByRole("option", { name: option }));
  };
  const save = () =>
    fireEvent.click(view.getByRole("button", { name: "Save" }));
  const value = (label: string) =>
    (view.getByLabelText(label) as HTMLInputElement).value;
  return { fake, view, start, type, pick, save, value };
}

const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;

test("starts on the chosen day without a repeat", async () => {
  const { fake, view, start, type, save, value } = await open();
  expect(document.activeElement).toBe(view.getByLabelText("Title"));
  await fireEvent.click(view.getByText("Cancel"));
  await waitFor(() => {
    expect(document.activeElement?.textContent.trim()).toBe("New event");
  });
  await fireEvent.click(
    view.getByRole("button", { name: /^Friday, 19 March/ }),
  );
  await start();
  expect(value("Starts on")).toBe("2027-03-19");
  expect(view.getByRole("combobox", { name: "Repeats" }).textContent).toContain(
    "Does not repeat",
  );
  expect(view.getByRole("form").textContent).toContain(
    "Everyone in your household except guests can see and change this event.",
  );
  await type("Title", " Choir ");
  await type("Starts at", "19:30");
  await type("Notes", "Bring water\nand the folder");
  expect(value("Ends at")).toBe("20:30");
  await save();
  await view.findByRole("grid");
  expect(fake.sent[0]?.path).toBe(events);
  expect(fake.bodies).toEqual([
    {
      calendar,
      title: "Choir",
      start: { date_time: "2027-03-19T19:30:00", time_zone: zone },
      end: { date_time: "2027-03-19T20:30:00", time_zone: zone },
      repeat: null,
      location: null,
      notes: "Bring water\nand the folder",
    },
  ]);
});

test("all day hides the times", async () => {
  const { fake, view, type, save, value } = await open();
  await type("Title", "Holiday");
  await fireEvent.click(view.getByLabelText("All day"));
  expect(view.queryByLabelText("Starts at")).toBeNull();
  expect(view.queryByLabelText("Ends at")).toBeNull();
  expect(view.queryByText("Change time zone")).toBeNull();
  await type("Last day", "2027-03-19");
  await type("First day", "2027-03-30");
  expect(value("Last day")).toBe("2027-04-01");
  await save();
  await view.findByRole("grid");
  expect(fake.bodies[0]).toMatchObject({
    start: { date: "2027-03-30" },
    end: { date: "2027-04-02" },
  });
});

test("saves every repeat the server offers", async () => {
  const { fake, view, start, type, pick, save } = await open();
  const saved = async (repeat: unknown) => {
    await save();
    await view.findByRole("grid");
    expect(fake.bodies.at(-1)?.["repeat"]).toEqual(repeat);
    await start();
    await type("Title", "Choir");
  };
  await type("Title", "Choir");
  await pick("Repeats", "Every day");
  await type("Every how many days", "3");
  await pick("Stops", "After a number of times");
  await type("How many times", "5");
  await saved({ frequency: "daily", interval: 3, count: 5 });

  await pick("Repeats", "Every week");
  const wednesday = view.getByLabelText("Wednesday") as HTMLInputElement;
  expect([wednesday.checked, wednesday.disabled]).toEqual([true, true]);
  await fireEvent.click(view.getByLabelText("Monday"));
  await fireEvent.click(view.getByLabelText("Friday"));
  await fireEvent.click(view.getByLabelText("Friday"));
  await pick("Stops", "After a date");
  await type("Last possible day", "2027-06-30");
  await saved({
    frequency: "weekly",
    interval: 1,
    weekdays: ["mo", "we"],
    until: "2027-06-30",
  });

  // One weekday alone follows the start.
  await pick("Repeats", "Every week");
  await type("Starts on", "2027-03-18");
  await saved({ frequency: "weekly", interval: 1, weekdays: ["th"] });

  await pick("Repeats", "Every month");
  await type("Starts on", "2027-03-31");
  expect(view.getByText("Months without a day 31 are left out.")).toBeTruthy();
  await saved({ frequency: "monthly", interval: 1 });

  await pick("Repeats", "Every year");
  await saved({ frequency: "yearly", interval: 1 });
});

test("retries the same save", async () => {
  const { fake, view, type, save, value } = await open(0, 500, 201);
  await type("Title", "Choir");
  await save();
  expect((await view.findByRole("alert")).textContent).toContain("only once");
  // It may have been saved as it is, so it cannot be changed now.
  expect(
    view.getByLabelText("Title").closest("fieldset:disabled"),
  ).toBeTruthy();
  expect(value("Title")).toBe("Choir");
  const again = () =>
    fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await again();
  await waitFor(() => {
    expect(view.getByRole("button", { name: "Try again" })).toBeTruthy();
  });
  await again();
  await view.findByText("Choir", { selector: "button" });
  expect(fake.sent).toHaveLength(3);
  expect(fake.sent[1]).toEqual(fake.sent[0]);
  expect(fake.sent[2]).toEqual(fake.sent[0]);
  expect(
    new Headers(fake.sent[0]?.init.headers).get("Idempotency-Key"),
  ).toBeTruthy();
});

test.each([408, 409, 425, 429, 502])(
  "a save that ends in %i is only repeated as it was",
  async (status) => {
    const { fake, view, type, save } = await open(status, 201);
    await type("Title", "Choir");
    await save();
    await fireEvent.click(
      await view.findByRole("button", { name: "Try again" }),
    );
    await view.findByText("Choir", { selector: "button" });
    expect(fake.sent).toHaveLength(2);
    expect(fake.sent[1]).toEqual(fake.sent[0]);
  },
);

test("does not repeat a new event after a day", async () => {
  const { fake, view, type, save, value } = await open(0);
  await type("Title", "Choir");
  await save();
  const again = await view.findByRole("button", { name: "Try again" });
  vi.setSystemTime(new Date("2027-03-18T10:00:00"));
  await fireEvent.click(again);
  // It would make a second event, so the person has to look first.
  await view.findByText(/too old to repeat/);
  expect(fake.sent).toHaveLength(1);
  expect(value("Title")).toBe("Choir");
});

test("says what is wrong at the field and keeps the draft", async () => {
  const refusal = Response.json(
    {
      title: "Validation failed",
      errors: [{ pointer: "/end", detail: "The clocks change." }],
    },
    { status: 400, headers: { "Content-Type": "application/problem+json" } },
  );
  const { fake, view, type, save, value } = await open(refusal, 507);
  await type("Ends at", "08:00");
  await save();
  const title = view.getByLabelText("Title");
  expect(title.getAttribute("aria-invalid")).toBe("true");
  await waitFor(() => {
    expect(document.activeElement).toBe(title);
  });
  expect(view.getByText("End after the start.")).toBeTruthy();
  expect(fake.sent).toHaveLength(0);

  await type("Title", "Choir");
  await type("Ends at", "10:00");
  await save();
  await view.findByText("The clocks change.");
  await type("Ends at", "11:00");
  await save();
  expect((await view.findByRole("alert")).textContent).toContain("Refused");
  expect(value("Title")).toBe("Choir");
  // A corrected event is another request.
  const keys = fake.sent.map(({ init }) =>
    new Headers(init.headers).get("Idempotency-Key"),
  );
  expect(new Set(keys).size).toBe(2);
});

test("denied creation clears the draft", async () => {
  const { view, type, save } = await open(403);
  await type("Title", "Choir");
  await save();
  await view.findByText("Refused");
  expect(view.queryByDisplayValue("Choir")).toBeNull();
  expect(view.queryByRole("grid")).toBeNull();
});

test("a refresh keeps what was typed", async () => {
  const { fake, type, value } = await open();
  await type("Title", "Choir");
  const asked = fake.asked.length;
  document.dispatchEvent(new Event("visibilitychange"));
  expect(value("Title")).toBe("Choir");
  expect(fake.asked).toHaveLength(asked);
});

test("fits a narrow window, large text and the keyboard", async () => {
  document.documentElement.style.fontSize = "200%";
  try {
    const { view, type, pick } = await open();
    await type("Title", "Donaudampfschifffahrtsgesellschaft".repeat(3));
    await pick("Repeats", "Every week");
    const section = view.container.querySelector("section");
    expect(section?.scrollWidth).toBe(section?.clientWidth);
    expect(await axeViolations(view.container)).toEqual([]);
    view.getByRole("combobox", { name: "Repeats" }).focus();
    await userEvent.keyboard("{Enter}{ArrowUp}{Enter}");
    expect(
      view.getByRole("combobox", { name: "Repeats" }).textContent,
    ).toContain("Every day");
  } finally {
    document.documentElement.style.fontSize = "";
  }
});
