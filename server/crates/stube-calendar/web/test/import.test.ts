import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Report } from "../src/import.ts";
import { action, calendar, club, Fake, own, place } from "./fake.ts";

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

const TEXT = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
const found: Report = {
  calendar: own,
  dry_run: true,
  new: 4_997,
  same: 3,
  different: 0,
  replaced: 0,
  private: 2,
  private_unclear: false,
  left_out: [
    {
      reason: "task",
      count: 12,
      parts: [
        { line: 812, title: "Buy milk" },
        { line: 830, title: null },
      ],
    },
    { reason: "unreadable", count: 1, parts: [{ line: 91, title: "Choir" }] },
  ],
};

type Answer = number | Partial<Report> | Response;

/** Opens the page for an import. Answers its requests in turn, and 0 loses the connection. */
async function open(...answers: Answer[]) {
  const fake = new Fake();
  fake.calendars.push(
    place(club, "added", "Club", "red", {
      seen_by: "people",
      people: ["stube:core:account:b"],
    }),
  );
  fake.event = (path, init) => {
    const url = new URL(path, "https://stube.example");
    expect(init?.method).toBe("POST");
    const answer = answers.shift() ?? {};
    if (answer === 0) throw new TypeError("Failed to fetch");
    if (typeof answer === "number") return Fake.problem(answer, "Refused");
    if (answer instanceof Response) return answer;
    const id = /calendars\/([^/]+)\/import$/.exec(url.pathname)?.[1] ?? "";
    return Response.json({
      ...found,
      calendar: "stube:calendar:calendar:" + id,
      dry_run: url.searchParams.has("dry_run"),
      ...answer,
    });
  };
  const view = fake.open();
  await action(view, "Import");
  await view.findByRole("heading", { name: "Import a calendar" });
  const press = async (name: string | RegExp) =>
    fireEvent.click(await view.findByRole("button", { name }));
  const pick = async (file = new File([TEXT], "home.ics")) => {
    const input = view.container.querySelector<HTMLInputElement>("[type=file]");
    if (!input) throw new Error("No file input");
    const chosen = new DataTransfer();
    chosen.items.add(file);
    input.files = chosen.files;
    await fireEvent.change(input);
  };
  /** What was asked: the calendar, the choices and the text of the file. */
  const asked = () =>
    Promise.all(
      fake.sent.map(async ({ path, init }) => {
        const url = new URL(path, "https://stube.example");
        return {
          to: url.pathname.includes(own.slice(-36)) ? "private" : "shared",
          choices: [...url.searchParams.keys()].join(" "),
          text: await new Response(init.body).text(),
        };
      }),
    );
  return { fake, view, press, pick, asked };
}

const problem = (status: number, detail: string) =>
  Response.json(
    { title: "Refused", detail, errors: [] },
    { status, headers: { "Content-Type": "application/problem+json" } },
  );

test("shows counts and reasons before importing", async () => {
  const { view, press, pick, asked, fake } = await open({}, { new: 4_997 });
  // The private calendar comes first, and the page says who sees it.
  expect(
    view
      .getAllByRole("radio")
      .map((radio) => (radio as HTMLInputElement).value),
  ).toEqual([own, calendar, club]);
  expect(view.getByText(/Only you see these events in Stube/)).toBeTruthy();
  await pick();
  await view.findByText("4,997 new events");
  expect(view.getByText("3 events are already there")).toBeTruthy();
  expect(view.getByText("home.ics")).toBeTruthy();
  await fireEvent.click(view.getByText("12 tasks"));
  expect(view.getByText("Buy milk")).toBeTruthy();
  expect(view.getByText("Line 812")).toBeTruthy();
  expect(view.getByText("and 10 more")).toBeTruthy();
  expect(view.getByText("1 damaged entry")).toBeTruthy();
  // Nobody else sees them, so there is nothing to ask about private ones.
  expect(view.queryByRole("checkbox", { name: /marked private/ })).toBeNull();
  expect(await asked()).toEqual([
    { to: "private", choices: "dry_run", text: TEXT },
  ]);

  await press("Import 4,997 events");
  await view.findByText("4,997 events added to Private");
  expect((await asked())[1]).toEqual({
    to: "private",
    choices: "",
    text: TEXT,
  });
  const months = fake.asked.length;
  await press("Show calendar");
  await view.findByRole("grid");
  await waitFor(() => {
    expect(fake.asked.length).toBeGreaterThan(months);
  });
});

test.each([
  {
    name: "Household",
    who: /Everyone in your household except guests can see/,
  },
  { name: "Club", who: "You and 1 other person can see these events." },
])("$name takes private events only when asked", async ({ name, who }) => {
  const left = [{ reason: "private" as const, count: 2, parts: [] }];
  const { view, press, pick, asked } = await open(
    {},
    { new: 4_995, left_out: left },
    { new: 4_997, left_out: [] },
    { new: 4_997, left_out: [] },
  );
  await pick();
  await view.findByText("4,997 new events");
  await fireEvent.click(view.getByRole("radio", { name }));
  await view.findByText("4,995 new events");
  expect(view.getByText(who)).toBeTruthy();
  expect(view.getByText("2 events marked private")).toBeTruthy();
  await fireEvent.click(
    view.getByRole("checkbox", { name: "Also import 2 events marked private" }),
  );
  await view.findByText("4,997 new events");
  await press("Import 4,997 events");
  await view.findByText(`4,997 events added to ${name}`);
  expect((await asked()).map(({ to, choices }) => [to, choices])).toEqual([
    ["private", "dry_run"],
    ["shared", "dry_run"],
    ["shared", "dry_run include_private"],
    ["shared", "include_private"],
  ]);
});

test("asks what to do with different events", async () => {
  const some = { new: 1, same: 0, different: 2, left_out: [] };
  const { view, press, pick, asked } = await open(some, {
    ...some,
    replaced: 2,
  });
  await pick();
  const keep = await view.findByRole("radio", {
    name: "Keep them as in Stube",
  });
  expect((keep as HTMLInputElement).checked).toBe(true);
  expect(view.getByRole("button", { name: "Import 1 event" })).toBeTruthy();
  await fireEvent.click(
    view.getByRole("radio", { name: "Replace them with the file" }),
  );
  await press("Import 3 events");
  await view.findByText("1 event added to Private");
  expect(view.getByText("2 events replaced")).toBeTruthy();
  expect((await asked())[1]?.choices).toBe("replace");
});

test("retries the same import", async () => {
  const { view, press, pick, asked } = await open({}, 0, {
    new: 0,
    same: 5_000,
  });
  await pick();
  await press("Import 4,997 events");
  const alert = await view.findByRole("alert");
  expect(alert.textContent).toMatch(/already there are not added twice/);
  // What is sent again is what was sent.
  for (const radio of view.getAllByRole("radio"))
    expect((radio as HTMLInputElement).disabled).toBe(true);
  await press("Try again");
  await view.findByText("5,000 events were already there");
  const [, first, second] = await asked();
  expect(second).toEqual(first);
});

test("a file with nothing new imports nothing", async () => {
  const { view, pick } = await open({ new: 0, same: 3, left_out: [] });
  await pick();
  await view.findByText("Nothing to import");
  expect(view.queryByRole("button", { name: /^Import/ })).toBeNull();
});

test("says what is wrong with a file", async () => {
  const wrong = Response.json(
    {
      title: "Validation failed",
      errors: [{ pointer: "", detail: "This is not a calendar file (.ics)." }],
    },
    { status: 400, headers: { "Content-Type": "application/problem+json" } },
  );
  const { view, press, pick, fake } = await open(
    wrong,
    problem(507, "A calendar holds at most 20000 events."),
    problem(429, "Stube is reading other calendar files."),
    0,
    {},
  );
  await pick();
  await view.findByText("This is not a calendar file (.ics).");
  await pick();
  await view.findByText("A calendar holds at most 20000 events.");
  await pick();
  await view.findByText("Stube is reading other calendar files.");
  await press("Try again");
  await view.findByText(/Could not check the file/);
  await press("Try again");
  await view.findByText("4,997 new events");
  // Too large for the server, so it is not even read.
  const sent = fake.sent.length;
  const large = new File([TEXT], "large.ics");
  Object.defineProperty(large, "size", { value: 33 << 20 });
  const input = view.container.querySelector("[type=file]");
  if (!input) throw new Error("No file input");
  Object.defineProperty(input, "files", { value: [large] });
  await fireEvent.change(input);
  await view.findByText(/larger than 32 MiB/);
  expect(view.queryByText("4,997 new events")).toBeNull();
  expect(fake.sent.length).toBe(sent);
});

test("asks before importing events that may be private", async () => {
  const { view, pick } = await open({
    private: 1,
    private_unclear: true,
    left_out: [
      {
        reason: "may_be_private",
        count: 1,
        parts: [{ line: 10, title: "School trip" }],
      },
    ],
  });
  await fireEvent.click(view.getByRole("radio", { name: "Household" }));
  await pick();
  expect(
    await view.findByText(
      "Stube cannot tell which events in this file are private. They stay out of a calendar that others can see unless you include them.",
    ),
  ).toBeTruthy();
  expect(
    view.getByRole("checkbox", {
      name: /Also import 1 event, which may be private/,
    }),
  ).toBeTruthy();
  expect(
    view.getByText("Others can then see private events too."),
  ).toBeTruthy();
  expect(view.queryByText("They are not private any more then.")).toBeNull();
});

test("an ended sign-in says so, and lost access ends the import", async () => {
  const { view, press, pick } = await open({}, 401, {}, 404);
  await pick();
  await press("Import 4,997 events");
  expect((await view.findByRole("alert")).textContent).toMatch(/signed out/);
  await pick();
  await press("Import 4,997 events");
  await view.findByText("Refused");
  expect(view.queryByRole("heading", { name: "Import a calendar" })).toBeNull();
});

test("Back returns to the month, but not while events are stored", async () => {
  const { fake, view, press, pick } = await open({}, {});
  await pick();
  await view.findByText("4,997 new events");
  let release: () => void = () => undefined;
  fake.hold = new Promise((resolve) => (release = resolve));
  await press("Import 4,997 events");
  await view.findByText(/Importing/);
  fake.ctx.navigate("/");
  expect(view.getByText(/Importing/)).toBeTruthy();
  release();
  await view.findByText("4,997 events added to Private");
  fake.hold = undefined;
  fake.ctx.navigate("/");
  await view.findByRole("grid");
});

test.each([360, 1100])("the import fits %s pixels", async (width) => {
  await page.viewport(width, 740);
  document.documentElement.style.fontSize = "200%";
  try {
    const { view, pick } = await open({ different: 2 });
    await pick(new File([TEXT], "Donaudampfschifffahrt".repeat(6) + ".ics"));
    await fireEvent.click(await view.findByText("12 tasks"));
    const section = view.container.querySelector("section");
    expect(section?.scrollWidth).toBe(section?.clientWidth);
    expect(await axeViolations(view.container)).toEqual([]);
  } finally {
    document.documentElement.style.fontSize = "";
  }
});

test("sends a file to a calendar that the person added", async () => {
  const { fake, view, pick } = await open({});
  await fireEvent.click(view.getByRole("radio", { name: "Club" }));
  expect(
    view.getByText(/You and 1 other person can see these events/),
  ).toBeTruthy();
  await pick();
  await view.findByText("4,997 new events");
  expect(fake.sent[0]?.path).toContain(`/calendars/${club.slice(-36)}/import?`);
});
