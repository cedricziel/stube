import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { club, Fake, id, occurrence, own, place } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const event = (n: number, ...rest: Parameters<typeof occurrence>) =>
  occurrence(rest[0], rest[1], rest[2], {
    id: `stube:calendar:event:${id.slice(0, -1)}${String(n)}`,
    ...rest[3],
  });
function busy() {
  const fake = new Fake();
  fake.calendars.push(place(club, "added", "Club", "red"));
  fake.days = [
    event(1, "Fair", "2027-03-16", "2027-03-19"),
    event(2, "Bins", "2027-03-15", "2027-03-16"),
    event(3, "Dentist", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      calendar: own,
    }),
    event(4, "Training", "2027-03-18T11:00:00", "2027-03-18T12:30:00", {
      calendar: club,
    }),
    event(5, "Dinner", "2027-03-18T19:00:00", "2027-03-18T21:00:00"),
  ];
  return fake;
}
async function open(width: number, as = "Week", fake = busy()) {
  await page.viewport(width, 740);
  const view = fake.open();
  await fireEvent.click(view.getByRole("radio", { name: as }));
  const hours = await view.findByRole("region", { name: "Hours" });
  await within(hours).findByRole("button", { name: /^Training/ });
  const block = (name: RegExp) => {
    const [first] = within(hours).getAllByRole("button", { name });
    if (!first) throw new Error("No block");
    return first;
  };
  /** The titles below the hours. */
  const list = () => view.container.querySelector<HTMLElement>("[data-list]");
  const titles = () =>
    [...(list()?.querySelectorAll("li button") ?? [])].map((row) =>
      row.textContent.trim(),
    );
  return { fake, view, hours, block, list, titles };
}
const form = (view: ReturnType<Fake["open"]>) => view.queryByRole("form");

test.each(["Week", "Work week"])(
  "%s on a phone lists the chosen day below the hours",
  async (as) => {
    const { view, block, list, titles } = await open(360, as);
    expect(titles()).toEqual(["Fair", "Dentist"]);
    expect(list()?.querySelector("h3")?.textContent).toBe(
      "Wednesday, 17 March 2027",
    );
    await fireEvent.click(block(/^Training/));
    expect(form(view)).toBeNull();
    expect(titles()).toEqual(["Fair", "Training", "Dinner"]);
    const marked = list()?.querySelector<HTMLElement>('[aria-current="true"]');
    expect(marked?.textContent.trim()).toBe("Training");
    await waitFor(() => {
      expect(document.activeElement).toBe(marked);
    });
    const seen = marked?.getBoundingClientRect();
    expect(seen?.top).toBeGreaterThanOrEqual(0);
    expect(seen?.bottom).toBeLessThanOrEqual(740);
    expect(await axeViolations(view.container)).toEqual([]);
  },
);

test("an event of the list opens, and closes back to its row", async () => {
  const { fake, view, block, list } = await open(360);
  fake.event = () =>
    Response.json({
      ical: "",
      etag: '"tag"',
      has_reminder: false,
      event: {
        calendar: club,
        title: "Training",
        start: { date_time: "2027-03-18T11:00:00", time_zone: "UTC" },
        end: { date_time: "2027-03-18T12:30:00", time_zone: "UTC" },
        repeat: null,
        location: null,
        notes: null,
      },
    });
  await fireEvent.click(block(/^Training/));
  await userEvent.keyboard("{Enter}");
  await view.findByRole("form", { name: "Training" });
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(list()?.contains(document.activeElement)).toBe(true);
  });
  expect(document.activeElement?.textContent.trim()).toBe("Training");
});

test("a bar over several days has its title, one of a single day does not", async () => {
  const { block, hours } = await open(360);
  expect(block(/^Fair/).innerText.trim()).toBe("Fair");
  expect(block(/^Bins/).innerText.trim()).toBe("");
  expect(hours.scrollWidth).toBe(hours.clientWidth);
  // The title is not covered by the days that follow.
  const levels = [...hours.querySelectorAll("[data-empty]")].map((above) =>
    Number(getComputedStyle(above).zIndex),
  );
  expect(levels).toEqual([...levels].sort((a, b) => b - a));
  expect(new Set(levels).size).toBe(7);
});

test("a wide week has no list, and its blocks open", async () => {
  const { fake, block, list } = await open(700);
  expect(list()).toBeNull();
  const asked: string[] = [];
  fake.event = (path) => {
    asked.push(path);
    return undefined;
  };
  await fireEvent.click(block(/^Training/));
  await waitFor(() => {
    expect(asked).toHaveLength(1);
  });
});

test("Month shows which calendars a day has", async () => {
  await page.viewport(320, 568);
  const fake = busy();
  fake.calendars.push(
    place(club.replace(/2$/, "3"), "added", "Choir", "green"),
  );
  fake.days.push(
    event(6, "Lunch", "2027-03-18T12:00:00", "2027-03-18T13:00:00", {
      calendar: own,
    }),
    event(7, "Rehearsal", "2027-03-18T14:00:00", "2027-03-18T15:00:00", {
      calendar: club.replace(/2$/, "3"),
    }),
  );
  const view = fake.open();
  await fireEvent.click(view.getByRole("radio", { name: "Month" }));
  const day = await view.findByRole("button", {
    name: "Thursday, 18 March 2027, 5 events",
  });
  const cell = day.closest("td");
  const dots = [...(cell?.querySelectorAll<HTMLElement>(".dot") ?? [])];
  expect(dots.filter((dot) => dot.offsetWidth > 0)).toHaveLength(3);
  expect(new Set(dots.map((dot) => getComputedStyle(dot).backgroundColor)).size).toBe(3);
  // A colour is never the only sign, and the names are not cut at three.
  const names = document.getElementById(
    day.getAttribute("aria-describedby") ?? "",
  );
  expect(names?.textContent.trim()).toBe("Private, Household, Club, Choir");
  const none = view.getByRole("button", { name: /^Friday, 26 March/ });
  expect(none.getAttribute("aria-describedby")).toBeNull();
  // They stay between the edges of the day.
  const edges = cell?.getBoundingClientRect();
  const many = cell?.querySelector(".many")?.getBoundingClientRect();
  expect(many?.left).toBeGreaterThan((edges?.left ?? 0) + 1);
  expect(dots.at(-1)?.getBoundingClientRect().right).toBeLessThan(
    (edges?.right ?? 0) - 1,
  );
  expect(await axeViolations(view.container)).toEqual([]);
});
