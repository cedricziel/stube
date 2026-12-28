import { cleanup, fireEvent } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { calendar, Fake, newEvent, occurrence, own } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const EVERYONE =
  "Everyone in your household except guests can see and change this event.";
const ONLY_YOU = "Only you see this event in Stube.";
const SERVER = "Whoever runs the server can reach the stored data.";

async function openForm(fake = new Fake()) {
  fake.event = () => Response.json({ etag: '"new"' }, { status: 201 });
  const view = fake.open();
  const start = () => newEvent(view);
  const form = await start();
  const save = async () => {
    await fireEvent.input(view.getByLabelText("Title"), {
      target: { value: "Clinic" },
    });
    await fireEvent.click(view.getByRole("button", { name: "Save" }));
    await view.findByRole("grid");
  };
  return { fake, view, form, start, save };
}

test("starts in Private and names the audience", async () => {
  const { fake, view, form, start, save } = await openForm();
  const radio = (name: string) =>
    view.getByRole("radio", { name }) as HTMLInputElement;
  expect(view.getByRole("radiogroup", { name: "Calendar" })).toBeTruthy();
  expect(radio("Private").checked).toBe(true);
  expect(form.textContent).toContain(ONLY_YOU);
  expect(form.textContent).toContain(SERVER);
  expect(await axeViolations(view.container)).toEqual([]);
  await save();

  await start();
  // The choice from before is not remembered.
  expect(radio("Private").checked).toBe(true);
  await fireEvent.click(radio("Household"));
  expect(view.getByRole("form").textContent).toContain(EVERYONE);
  expect(view.getByRole("form").textContent).not.toContain(ONLY_YOU);
  await save();
  expect(fake.bodies.map((body) => body["calendar"])).toEqual([own, calendar]);
});

test("a guest has only Private and nothing to choose", async () => {
  const fake = new Fake();
  fake.calendars = [{ id: own, kind: "private" }];
  const { view, form, save } = await openForm(fake);
  expect(view.queryByRole("radiogroup")).toBeNull();
  expect(form.textContent).toContain(ONLY_YOU);
  await save();
  expect(fake.bodies[0]?.["calendar"]).toBe(own);
  expect(view.queryByRole("checkbox")).toBeNull();
});

test("shows or hides each calendar", async () => {
  const fake = new Fake();
  fake.days = [
    occurrence("Clinic", "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      calendar: own,
    }),
    occurrence("Choir", "2027-03-17T19:00:00", "2027-03-17T21:00:00", {
      id: "stube:calendar:event:other",
    }),
  ];
  const view = fake.open();
  const clinic = await view.findByRole("button", { name: "Clinic" });
  expect(clinic.closest("li")?.textContent).toContain("Private");
  const today = (count: string) =>
    view.getByRole("button", {
      name: new RegExp(`17 March 2027, today, ${count}`),
    });
  expect(today("2 events")).toBeTruthy();
  const box = (name: string) => view.getByRole("checkbox", { name });
  await fireEvent.click(box("Private"));
  expect(view.queryByText("Clinic")).toBeNull();
  expect(today("1 event")).toBeTruthy();
  await fireEvent.click(box("Household"));
  expect(today("no events")).toBeTruthy();
  expect(view.getByText("No events in the calendars you show")).toBeTruthy();
  await fireEvent.click(box("Private"));
  expect(view.getByRole("button", { name: "Clinic" })).toBeTruthy();
  expect(view.queryByRole("button", { name: "Choir" })).toBeNull();
  expect(fake.asked).toHaveLength(1);
  expect(await axeViolations(view.container)).toEqual([]);

  // A new event is never hidden from the person who made it.
  fake.event = () => Response.json({ etag: '"new"' }, { status: 201 });
  await newEvent(view);
  await fireEvent.click(await view.findByRole("radio", { name: "Household" }));
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Match" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  expect(await view.findByRole("button", { name: "Choir" })).toBeTruthy();
});
