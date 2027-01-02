import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import {
  action,
  calendar,
  club,
  edit,
  Fake,
  id,
  newEvent,
  occurrence,
  own,
  place,
  toCalendar,
} from "./fake.ts";

beforeEach(async () => {
  await page.viewport(1100, 800);
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
  vi.useRealTimers();
});

const on = (title: string, calendar: string, last: string) =>
  occurrence(title, "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
    calendar,
    id: `stube:calendar:event:${id.slice(0, -1)}${last}`,
  });
function three(...hidden: string[]) {
  const fake = new Fake();
  fake.calendars = [...fake.calendars, place(club, "added", "Club", "red")].map(
    (one) => ({ ...one, hidden: hidden.includes(one.id) }),
  );
  fake.days = [
    on("Choir", calendar, "1"),
    on("Dentist", own, "2"),
    on("Practice", club, "3"),
  ];
  return fake;
}
type View = ReturnType<Fake["open"]>;
const box = (view: View, name: string) =>
  view.getByRole("checkbox", { name }) as HTMLInputElement;
const ready = (view: View) => view.findByRole("checkbox", { name: "Private" });
const sees = (view: View, title: string) =>
  view.queryAllByText(title, { selector: "button" }).length > 0;
const choices = (fake: Fake) =>
  fake.sent
    .filter(({ path }) => path.endsWith("/display"))
    .map(({ path, init }) => [
      path.split("/").at(-2),
      JSON.parse(init.body as string) as unknown,
    ]);
const last = (id: string) => id.slice(-36);

test("keeps a hidden calendar hidden after a reload", async () => {
  const fake = three();
  let view = fake.open();
  await view.findByRole("button", { name: "Dentist" });
  await fireEvent.click(box(view, "Private"));
  // At once, before the server has answered.
  expect(sees(view, "Dentist")).toBe(false);
  await waitFor(() => {
    expect(choices(fake)).toEqual([[last(own), { hidden: true }]]);
  });
  cleanup();

  view = fake.open();
  await view.findByRole("button", { name: "Choir" });
  expect(box(view, "Private").checked).toBe(false);
  expect(sees(view, "Dentist")).toBe(false);
  // Its events do not use up the answer.
  expect(fake.asked.at(-1)?.get("shown")).toBe("true");
  await fireEvent.click(box(view, "Private"));
  expect(await view.findByRole("button", { name: "Dentist" })).toBeTruthy();
  await waitFor(() => {
    expect(choices(fake).at(-1)).toEqual([last(own), { hidden: false }]);
  });
});

test.each([0, 500])(
  "a choice that fails with %i is put back",
  async (status) => {
    const fake = three(club);
    fake.display = status;
    const view = fake.open();
    await view.findByRole("button", { name: "Dentist" });
    await fireEvent.click(box(view, "Private"));
    const said = await view.findByRole("alert");
    expect(said.textContent).toBe("Could not hide “Private”. Try again.");
    expect(box(view, "Private").checked).toBe(true);
    expect(sees(view, "Dentist")).toBe(true);
    await fireEvent.click(box(view, "Club"));
    await view.findByText("Could not show “Club”. Try again.");
    expect(box(view, "Club").checked).toBe(false);
    expect(sees(view, "Practice")).toBe(false);
    fake.display = 200;
    await fireEvent.click(box(view, "Private"));
    await waitFor(() => {
      expect(fake.calendars[1]?.hidden).toBe(true);
    });
    expect(box(view, "Private").checked).toBe(false);
  },
);

test("the last of several quick choices stays", async () => {
  const fake = three();
  const view = fake.open();
  await ready(view);
  for (let n = 0; n < 3; n++) await fireEvent.click(box(view, "Private"));
  await waitFor(() => {
    expect(fake.calendars[1]?.hidden).toBe(true);
  });
  await fireEvent.click(box(view, "Private"));
  await waitFor(() => {
    expect(fake.calendars[1]?.hidden).toBe(false);
  });
  expect(box(view, "Private").checked).toBe(true);
});

test("a calendar that is gone is not there any more", async () => {
  const fake = three();
  const view = fake.open();
  await ready(view);
  fake.display = 404;
  fake.calendars.pop();
  await fireEvent.click(box(view, "Club"));
  await view.findByText("“Club” is not there any more.");
  expect(view.queryByRole("checkbox", { name: "Club" })).toBeNull();
});

async function saveIn(view: View, name: string) {
  await newEvent(view);
  await fireEvent.click(await view.findByRole("radio", { name }));
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Match" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  await view.findByRole("grid");
}

test("shows only the calendar that was saved to", async () => {
  const fake = three(own, club);
  fake.event = () => Response.json({ etag: '"new"' }, { status: 201 });
  const view = fake.open();
  await ready(view);
  await saveIn(view, "Club");
  await view.findByRole("button", { name: "Practice" });
  expect(box(view, "Private").checked).toBe(false);
  await waitFor(() => {
    expect(choices(fake)).toEqual([[last(club), { hidden: false }]]);
  });
});

test("a saved event shows also when that is not kept", async () => {
  const fake = three(club);
  fake.event = () => Response.json({ etag: '"new"' }, { status: 201 });
  fake.display = 500;
  const view = fake.open();
  await ready(view);
  await saveIn(view, "Club");
  await view.findByRole("button", { name: "Practice" });
  await waitFor(() => {
    expect(choices(fake)).toHaveLength(1);
  });
  expect(sees(view, "Practice")).toBe(true);
});

test("a link shows its event and leaves the choice as it is", async () => {
  const fake = three(own, club);
  const event = `/event/${id.slice(0, -1)}2?day=2027-03-17`;
  let view = fake.open("en-GB", event);
  await view.findByRole("button", { name: "Dentist" });
  expect(box(view, "Private").checked).toBe(true);
  expect(box(view, "Club").checked).toBe(false);
  expect(sees(view, "Practice")).toBe(false);
  expect(choices(fake)).toEqual([]);
  cleanup();
  view = fake.open();
  await view.findByRole("button", { name: "Choir" });
  expect(box(view, "Private").checked).toBe(false);
});

test("an older server is asked for nothing that it does not know", async () => {
  const fake = three();
  fake.older = true;
  const view = fake.open();
  await view.findByRole("button", { name: "Dentist" });
  await fireEvent.click(box(view, "Private"));
  expect(sees(view, "Dentist")).toBe(false);
  await fireEvent.click(box(view, "Private"));
  expect(await view.findByRole("button", { name: "Dentist" })).toBeTruthy();
  expect(fake.sent).toEqual([]);
  expect(view.queryByRole("alert")).toBeNull();
});

/** All but Private are hidden. The event there is then put into Club. */
async function putInClub(how: "menu" | "form" | "import") {
  const fake = three(calendar, club);
  fake.event = (path, init) => {
    if (path.includes("/import"))
      return Response.json({
        calendar: club,
        dry_run: path.includes("dry_run"),
        new: 1,
        same: 0,
        different: 0,
        replaced: 0,
        private: 0,
        private_unclear: false,
        left_out: [],
      });
    if (!init?.method)
      return Response.json({
        etag: '"now"',
        event: {
          calendar: own,
          title: "Dentist",
          start: { date: "2027-03-17" },
          end: { date: "2027-03-18" },
          repeat: null,
          location: null,
          notes: null,
        },
        has_reminder: false,
      });
    return new Response(null, { status: 204 });
  };
  const view = fake.open();
  const dentist = await view.findByRole("button", { name: "Dentist" });
  const press = async (name: string, role = "button") =>
    fireEvent.click(await view.findByRole(role, { name }));
  if (how === "import") {
    await action(view, "Import");
    await press("Club", "radio");
    const input = view.container.querySelector<HTMLInputElement>("[type=file]");
    if (!input) throw new Error("No file input");
    const files = new DataTransfer();
    files.items.add(new File(["BEGIN:VCALENDAR"], "home.ics"));
    input.files = files.files;
    await fireEvent.change(input);
    await press("Import 1 event");
    await press("Show calendar");
  } else {
    if (how === "form") await fireEvent.click(dentist);
    else await userEvent.click(dentist, { button: "right" });
    if (how === "form") await edit(view);
    if (how === "form") await press("Move to …");
    await press(how === "form" ? "Club" : "Move to Club", "menuitem");
    await view.findByRole("dialog");
    await press("Move to Club");
    if (how === "form") await toCalendar(view);
  }
  return { fake, view };
}

test.each(["menu", "form", "import"] as const)(
  "shows only the calendar that the %s put something into",
  async (how) => {
    const { fake, view } = await putInClub(how);
    await view.findByRole("button", { name: "Practice" });
    expect(box(view, "Club").checked).toBe(true);
    expect(box(view, "Household").checked).toBe(false);
    expect(sees(view, "Choir")).toBe(false);
    await waitFor(() => {
      expect(choices(fake)).toEqual([[last(club), { hidden: false }]]);
    });
  },
);

test.each([401, 403])(
  "a choice refused with %i clears the page",
  async (status) => {
    const fake = three(club);
    fake.display = status;
    const view = fake.open();
    await view.findByRole("button", { name: "Dentist" });
    await fireEvent.click(box(view, "Household"));
    await view.findByText("Refused");
    for (const title of ["Choir", "Dentist", "Practice"])
      expect(sees(view, title)).toBe(false);
    expect(view.queryByRole("checkbox")).toBeNull();
    expect(view.container.textContent).not.toContain("Club");
  },
);
