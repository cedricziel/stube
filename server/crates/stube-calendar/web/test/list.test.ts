import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import {
  action,
  calendar,
  club,
  Fake,
  occurrence,
  own,
  place,
} from "./fake.ts";

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  await page.viewport(1100, 800);
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const ANNA = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21";
const school = club.slice(0, -1) + "3";

function household() {
  const fake = new Fake();
  fake.calendars.push(
    place(club, "added", "Club", "red"),
    place(school, "added", "School", "pink", {
      seen_by: "people",
      owner: ANNA,
      can_change: false,
    }),
  );
  fake.members = [{ id: ANNA, display_name: "Anna", role: "member" }];
  fake.days = [
    occurrence("Clinic", "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      calendar: own,
    }),
  ];
  return fake;
}
type View = ReturnType<Fake["open"]>;
const button = (view: View, name: string | RegExp) =>
  view.getByRole("button", { name });

/** The groups and what is in them, in order. */
const groups = (inside: HTMLElement) =>
  within(inside)
    .getAllByRole("group")
    .filter((group) => group.hasAttribute("aria-labelledby"))
    .map((group) => [
      document.getElementById(group.getAttribute("aria-labelledby") ?? "")
        ?.textContent,
      ...within(group)
        .getAllByRole("checkbox")
        .map((box) => (box as HTMLInputElement).labels?.[0]?.textContent),
    ]);

test("groups calendars by who sees them", async () => {
  const view = household().open();
  await view.findByText("from Anna");
  const list = view.getByRole("group", { name: "Calendars to show" });
  expect(groups(list)).toEqual([
    ["Only you", "Private", "Club"],
    ["Shared with the household", "Household"],
    ["Shared with chosen people", "School"],
  ]);
  // Beside the month, not above it.
  const month = view.getByRole("grid").getBoundingClientRect();
  expect(list.getBoundingClientRect().right).toBeLessThanOrEqual(month.left);
  expect(view.queryByRole("button", { name: /^Calendars/ })).toBeNull();
  expect(await axeViolations(view.container)).toEqual([]);
});

test("drops a calendar that is gone", async () => {
  const fake = household();
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  fake.calendars.pop();
  await action(view, "Refresh");
  await waitFor(() => {
    expect(view.queryByRole("checkbox", { name: "School" })).toBeNull();
  });
  expect(view.queryByText("Shared with chosen people")).toBeNull();
});

test("a guest with one calendar has New event and no list", async () => {
  const fake = new Fake();
  fake.calendars = [place(own, "private", "Private", "teal")];
  const view = fake.open();
  await waitFor(() => {
    expect(view.queryByRole("group", { name: "Calendars to show" })).toBeNull();
  });
  expect(button(view, "New event")).toBeTruthy();
});

test("gives a calendar a colour for this person alone", async () => {
  const fake = household();
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: "More for Household" }),
  );
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Change colour for you" }),
  );
  const dialog = await view.findByRole("dialog", {
    name: "Your colour for “Household”",
  });
  expect(dialog.textContent).toContain("Nobody else sees a change.");
  expect(within(dialog).queryByLabelText("Name")).toBeNull();
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(within(dialog).getByRole("radio", { name: "Green" }));
  await fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(fake.sent.map(({ path }) => path)).toEqual([
    `/api/calendar/v1/calendars/${calendar.slice(-36)}/display`,
  ]);
  expect(fake.bodies).toEqual([{ colour: "green" }]);
});

/** Opens the colour that one person has for a calendar. */
async function ownColour(view: View, name: string) {
  await fireEvent.click(
    await view.findByRole("button", { name: `More for ${name}` }),
  );
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Change colour for you" }),
  );
  const dialog = within(await view.findByRole("dialog"));
  return {
    chosen: () =>
      dialog
        .getAllByRole("radio")
        .filter((radio) => (radio as HTMLInputElement).checked)
        .map((radio) =>
          (radio as HTMLInputElement).labels?.[0]?.textContent.trim(),
        ),
    choose: (name: string) =>
      fireEvent.click(dialog.getByRole("radio", { name })),
    save: async () => {
      await fireEvent.click(dialog.getByRole("button", { name: "Save" }));
      await waitFor(() => {
        expect(view.queryByRole("dialog")).toBeNull();
      });
    },
  };
}

/** Waits until the list has a calendar in this colour. */
const listedIn = (view: View, name: string, colour: string) =>
  waitFor(() => {
    const row = view.getByRole("checkbox", { name }).closest("[data-calendar]");
    expect(row?.innerHTML).toContain(`var(--swatch-${colour})`);
  });

test("goes back to the calendar's own colour", async () => {
  const fake = household();
  const view = fake.open();
  let dialog = await ownColour(view, "School");
  expect(dialog.chosen()).toEqual(["Calendar’s own (Pink)"]);
  await dialog.choose("Green");
  await dialog.save();
  await listedIn(view, "School", "green");
  dialog = await ownColour(view, "School");
  expect(dialog.chosen()).toEqual(["Green"]);
  await dialog.choose("Calendar’s own (Pink)");
  await dialog.save();
  await listedIn(view, "School", "pink");
  expect(fake.bodies).toEqual([{ colour: "green" }, { colour: null }]);

  // From here on it follows its owner.
  fake.calendars = fake.calendars.map((one) =>
    one.id === school ? { ...one, colour: "orange" } : one,
  );
  await action(view, "Refresh");
  await listedIn(view, "School", "orange");
  dialog = await ownColour(view, "School");
  expect(dialog.chosen()).toEqual(["Calendar’s own (Orange)"]);
});

test("Save without a change keeps the calendar's own colour", async () => {
  const fake = household();
  const view = fake.open();
  await (await ownColour(view, "Household")).save();
  expect(fake.bodies).toEqual([{ colour: null }]);
});

test("the owner undoes a colour that the phone chose", async () => {
  const fake = household();
  fake.calendars = fake.calendars.map((one) =>
    one.id === club ? { ...one, colour: "green", calendar_colour: "red" } : one,
  );
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: "More for Club" }),
  );
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Rename or change colour" }),
  );
  // This one is for everyone, so it starts with what everyone sees.
  const everyone = within(await view.findByRole("dialog"));
  expect(
    everyone.getByRole<HTMLInputElement>("radio", { name: "Red" }).checked,
  ).toBe(true);
  await fireEvent.click(everyone.getByRole("button", { name: "Cancel" }));
  const dialog = await ownColour(view, "Club");
  expect(dialog.chosen()).toEqual(["Green"]);
  await dialog.choose("Calendar’s own (Red)");
  await dialog.save();
  expect(fake.bodies).toEqual([{ colour: null }]);
});

test("an older server keeps no colour for one person", async () => {
  const fake = household();
  fake.older = true;
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: "More for Household" }),
  );
  await view.findByRole("menuitem", { name: "Save as a file" });
  expect(
    view.queryByRole("menuitem", { name: "Change colour for you" }),
  ).toBeNull();
});

async function narrow(fake = household()) {
  await page.viewport(360, 740);
  const view = fake.open();
  const opener = await view.findByRole("button", { name: "Calendars" });
  expect(view.queryByRole("checkbox")).toBeNull();
  await userEvent.click(opener);
  const panel = await view.findByRole("dialog", { name: "Calendars" });
  return { fake, view, opener, panel };
}

test("opens the calendars as a panel and returns the focus", async () => {
  const { fake, view, opener, panel } = await narrow();
  expect(groups(panel)).toHaveLength(3);
  expect(await axeViolations(view.container)).toEqual([]);
  expect(panel.scrollWidth).toBeLessThanOrEqual(panel.clientWidth);

  // It counts at once, behind the panel.
  await userEvent.click(
    within(panel).getByRole("checkbox", { name: "Private" }),
  );
  expect(opener.textContent.trim()).toBe("Calendars, 1 hidden");
  expect(view.queryByText("Clinic")).toBeNull();
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
  expect(fake.ctx.route.path).toBe("/");

  await userEvent.click(opener);
  await userEvent.click(await view.findByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(document.activeElement).toBe(opener);
  });
});

test("Back closes the panel first", async () => {
  const { fake, view } = await narrow();
  expect(fake.ctx.route.path).not.toBe("/");
  fake.ctx.navigate("/", { replace: true });
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(button(view, "Calendars")).toBeTruthy();
});

test("says in the panel that a choice was not kept", async () => {
  const fake = household();
  fake.display = 500;
  const { panel } = await narrow(fake);
  await userEvent.click(
    within(panel).getByRole("checkbox", { name: "Private" }),
  );
  expect((await within(panel).findByRole("alert")).textContent).toBe(
    "Could not hide “Private”. Try again.",
  );
});

test("a question about a calendar comes after the panel", async () => {
  const { fake, view, opener } = await narrow();
  await userEvent.click(button(view, "More for Club"));
  await userEvent.click(
    await view.findByRole("menuitem", { name: "Delete calendar" }),
  );
  const question = await view.findByRole("dialog", { name: "Delete “Club”?" });
  expect(view.getAllByRole("dialog")).toHaveLength(1);
  expect(fake.ctx.route.path).toBe("/");
  await userEvent.click(
    within(question).getByRole("button", { name: "Cancel" }),
  );
  await waitFor(() => {
    expect(document.activeElement).toBe(opener);
  });
});

test("a wide window has the list and no panel", async () => {
  const { fake, view } = await narrow();
  await page.viewport(1100, 800);
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(view.getByRole("checkbox", { name: "Club" })).toBeTruthy();
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
});

test.each([360, 600, 860, 1100])(
  "no view scrolls sideways at %i pixels",
  async (width) => {
    await page.viewport(width, 740);
    const fake = household();
    fake.calendars.push(
      place(club.slice(0, -1) + "4", "added", "W".repeat(60), "grey"),
    );
    const view = fake.open();
    await waitFor(() => {
      expect((button(view, "New event") as HTMLButtonElement).disabled).toBe(
        false,
      );
    });
    // A phone has no work week.
    for (const name of [
      "Day",
      ...(width < 560 ? [] : ["Work week"]),
      "Week",
      "Month",
    ]) {
      await fireEvent.click(view.getByRole("radio", { name }));
      for (const part of view.container.querySelectorAll(
        "section, .main, aside",
      ))
        expect(part.scrollWidth).toBeLessThanOrEqual(part.clientWidth);
    }
  },
);
