import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { action, club, Fake, own, place } from "./fake.ts";

beforeEach(async () => {
  await page.viewport(1100, 800);
});
afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

const API = "/api/calendar/v1/calendars";
const wrong = (pointer: string, detail: string) =>
  Response.json(
    { title: "Check the entry", errors: [{ pointer, detail }] },
    { status: 400, headers: { "Content-Type": "application/problem+json" } },
  );

/** Answers each change in turn: a status, an answer, or 0 for a lost connection. */
async function open(...answers: (number | Response)[]) {
  const fake = new Fake();
  fake.event = (_, init) => {
    const answer = answers.shift() ?? 200;
    if (answer === 0) throw new TypeError("Failed to fetch");
    if (answer instanceof Response) return answer;
    if (answer >= 400) return Fake.problem(answer, "Refused");
    const saved = {
      ...place(club, "added", "Club", "red"),
      ...(JSON.parse(init?.body as string) as object),
    };
    fake.calendars = [...fake.calendars.filter(({ id }) => id !== club), saved];
    return Response.json(saved, { status: answer });
  };
  const view = fake.open();
  await view.findByRole("checkbox", { name: "Private" });
  const press = async (name: string) =>
    fireEvent.click(await view.findByRole("button", { name }));
  const type = (value: string) =>
    fireEvent.input(view.getByLabelText("Name"), { target: { value } });
  const change = async () => {
    await press("More for Club");
    await fireEvent.click(
      await view.findByRole("menuitem", { name: "Rename or change colour" }),
    );
    return view.findByRole("dialog", { name: "Change “Club”" });
  };
  return { fake, view, press, type, change };
}

test("adds a calendar that only you see", async () => {
  const { fake, view, press, type } = await open(201);
  await press("New calendar");
  const dialog = await view.findByRole("dialog", { name: "New calendar" });
  expect(dialog.textContent).toContain(
    "Only you see this calendar and what is in it.",
  );
  expect(dialog.textContent).not.toContain("phone");
  // Teal and blue are taken by the two that everyone has.
  const colour = view.getByRole("radio", { name: "Purple" });
  expect((colour as HTMLInputElement).checked).toBe(true);
  expect(within(dialog).getAllByRole("radio")).toHaveLength(8);
  expect(await axeViolations(view.container)).toEqual([]);
  await type("Club");
  await fireEvent.click(view.getByRole("radio", { name: "Red" }));
  await press("Add calendar");

  await view.findByRole("checkbox", { name: "Club" });
  expect(view.queryByRole("dialog")).toBeNull();
  expect(fake.sent[0]?.path).toBe(API);
  expect(fake.bodies).toEqual([{ name: "Club", colour: "red" }]);
});

test("renames it and changes its colour", async () => {
  const { fake, view, press, type, change } = await open();
  fake.calendars.push(place(club, "added", "Club", "red"));
  await action(view, "Refresh");
  await change();
  const red = view.getByRole("radio", { name: "Red" });
  expect((red as HTMLInputElement).checked).toBe(true);
  await type("Chess");
  await fireEvent.click(view.getByRole("radio", { name: "Grey" }));
  await press("Save");
  await view.findByRole("checkbox", { name: "Chess" });
  expect(fake.sent[0]?.init.method).toBe("PATCH");
  expect(fake.sent[0]?.path).toBe(`${API}/${club.slice(-36)}`);
  expect(fake.bodies).toEqual([{ name: "Chess", colour: "grey" }]);
  // Private and Household keep their names.
  for (const name of ["Private", "Household"]) {
    await press(`More for ${name}`);
    expect(
      within(await view.findByRole("menu", { name: `More for ${name}` }))
        .getAllByRole("menuitem")
        .map((item) => item.textContent.trim()),
    ).toEqual(["Change colour for you", "Recently deleted", "Save as a file"]);
  }
});

test("says which field is wrong", async () => {
  const full = Response.json(
    { title: "Full", detail: "You can add 20 calendars." },
    { status: 507, headers: { "Content-Type": "application/problem+json" } },
  );
  const { fake, view, press, type } = await open(
    wrong("/name", "Give a name of 1 to 60 characters."),
    full,
    201,
  );
  await press("New calendar");
  await view.findByRole("dialog", { name: "New calendar" });
  // A name that the server refuses for a reason the window does not check.
  await type("Klub");
  await press("Add calendar");
  const name = view.getByLabelText("Name");
  await waitFor(() => {
    expect(name.getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(name);
  });
  expect(view.getByText("Give a name of 1 to 60 characters.")).toBeTruthy();
  expect(await axeViolations(view.container)).toEqual([]);

  await type("Club");
  await press("Add calendar");
  expect((await view.findByRole("alert")).textContent).toBe(
    "You can add 20 calendars.",
  );
  await press("Add calendar");
  await view.findByRole("checkbox", { name: "Club" });
  // Each of them was a new request, because the server had answered.
  const keys = fake.sent.map(({ init }) =>
    new Headers(init.headers).get("Idempotency-Key"),
  );
  expect(new Set(keys).size).toBe(3);
});

test("sends a lost request again as it was", async () => {
  const { fake, view, press, type } = await open(0, 201);
  await press("New calendar");
  await type("Club");
  await press("Add calendar");
  await view.findByText(/it is added only once/);
  const name = view.getByLabelText("Name");
  expect(name.closest("fieldset")?.disabled).toBe(true);
  await press("Try again");
  await view.findByRole("checkbox", { name: "Club" });
  expect(fake.sent[1]).toEqual(fake.sent[0]);
});

test("a calendar that is gone says so, and an ended access shows nothing", async () => {
  const { fake, view, press, change } = await open(404, 403);
  fake.calendars.push(place(club, "added", "Club", "red"));
  await action(view, "Refresh");
  await change();
  await press("Save");
  await view.findByText("“Club” is not there any more.");
  await change();
  await press("Save");
  await view.findByText("Refused");
  expect(view.queryByRole("checkbox")).toBeNull();
  expect(view.queryByText("Club")).toBeNull();
});

test("a guest adds no calendar", async () => {
  const fake = new Fake();
  fake.calendars = [place(own, "private", "Private", "teal")];
  const view = fake.open();
  await view.findByRole("grid");
  await waitFor(() => {
    const button = view.getByRole("button", { name: "New event" });
    if ((button as HTMLButtonElement).disabled) throw new Error("Loading");
  });
  expect(view.queryByRole("button", { name: "New calendar" })).toBeNull();
});

test("the dialog fits a phone in both themes", async () => {
  const { view, press } = await open();
  await page.viewport(360, 740);
  await press("Calendars");
  await press("New calendar");
  const dialog = await view.findByRole("dialog", { name: "New calendar" });
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset["theme"] = theme;
    expect(dialog.scrollWidth).toBeLessThanOrEqual(dialog.clientWidth);
    expect(await axeViolations(view.container)).toEqual([]);
  }
  delete document.documentElement.dataset["theme"];
});

test("a_missing_name_shows_at_the_field_before_anything_is_sent", async () => {
  const { fake, view, press, type } = await open(201);
  await press("New calendar");
  await view.findByRole("dialog", { name: "New calendar" });
  await type("  ");
  await press("Add calendar");

  const field = view.getByLabelText("Name");
  await waitFor(() => {
    expect(field.getAttribute("aria-invalid")).toBe("true");
  });
  expect(document.activeElement).toBe(field);
  view.getByText("Give the calendar a name.");
  expect(fake.sent).toEqual([]);

  await type("Club");
  await press("Add calendar");
  await view.findByRole("checkbox", { name: "Club" });
});
