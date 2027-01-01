import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { calendar, Fake, own, place } from "./fake.ts";

beforeEach(async () => {
  await page.viewport(1100, 800);
});
afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  await page.viewport(360, 740);
});

/** Opens a calendar page. Its menu names every calendar that can be saved. */
async function open(fake = new Fake()) {
  const view = fake.open();
  await waitFor(() => {
    const button = view.getByRole("button", { name: "New event" });
    if ((button as HTMLButtonElement).disabled) throw new Error("Loading");
  });
  const choose = async (name: string) => {
    await fireEvent.click(
      view.getByRole("button", { name: `More for ${name}` }),
    );
    await fireEvent.click(
      await view.findByRole("menuitem", { name: "Save as a file" }),
    );
  };
  return { fake, view, choose };
}

/** What the browser is told to download. */
function downloads() {
  const links: { path: string; name: string }[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    links.push({
      path: new URL(this.href).pathname,
      name: this.download,
    });
  });
  return links;
}

test("saves the calendar", async () => {
  const links = downloads();
  const { fake, choose } = await open();
  const asked: string[] = [];
  fake.event = (path) => {
    asked.push(path);
    return new Response("BEGIN:VCALENDAR");
  };
  await choose("Private");
  await waitFor(() => {
    expect(links).toHaveLength(1);
  });
  const path = (id: string) =>
    `/api/calendar/v1/calendars/${id.slice(-36)}/export`;
  expect(asked).toEqual([path(own)]);
  expect(links[0]).toEqual({ path: path(own), name: "Private calendar.ics" });

  await choose("Household");
  await waitFor(() => {
    expect(links[1]).toEqual({
      path: path(calendar),
      name: "Household calendar.ics",
    });
  });
});

test("a calendar that cannot be saved starts no download", async () => {
  const links = downloads();
  const { fake, choose } = await open();
  fake.event = () => Fake.problem(503, "Unavailable");
  await choose("Private");
  await waitFor(() => {
    expect(fake.ctx.calls.toast[0]?.message).toBe(
      "Private could not be saved. Try again.",
    );
  });
  expect(links).toEqual([]);
});

test("Hub saves with its own dialog and gets only the ID", async () => {
  const links = downloads();
  const { fake, choose } = await open();
  const saved: string[] = [];
  let answer = () => Promise.resolve({ saved: true });
  fake.ctx.objects.save = (id) => {
    saved.push(id as string);
    return answer();
  };
  await choose("Private");
  await waitFor(() => {
    expect(fake.ctx.calls.toast[0]?.message).toBe("Private saved.");
  });
  expect(saved).toEqual([own]);

  // Cancelling the dialog is no result to talk about.
  answer = () => Promise.resolve({ saved: false });
  await choose("Private");
  await waitFor(() => {
    expect(saved).toHaveLength(2);
  });
  expect(fake.ctx.calls.toast).toHaveLength(1);

  // A Hub from before this feature cannot save a calendar.
  answer = () =>
    Promise.reject(
      Object.assign(new Error("No file"), { code: "unsupported" }),
    );
  await choose("Private");
  await waitFor(() => {
    expect(fake.ctx.calls.toast[1]?.message).toBe(
      "This version of Hub cannot save a calendar. Update Hub, or open Stube in a browser.",
    );
  });
  expect(links).toEqual([]);
});

test("only calendars that the person has can be saved", async () => {
  const fake = new Fake();
  fake.calendars = [place(own, "private", "Private", "teal")];
  const { view } = await open(fake);
  await fireEvent.click(view.getByRole("button", { name: "More actions" }));
  await view.findByRole("menuitem", { name: "Save Private as a file" });
  expect(
    view.queryByRole("menuitem", { name: "Save Household as a file" }),
  ).toBeNull();
});

test("the actions fit a phone in both themes", async () => {
  await page.viewport(360, 740);
  const { view } = await open();
  const root = document.documentElement;
  const section = view.container.querySelector("section");
  await fireEvent.click(view.getByRole("button", { name: "More actions" }));
  await view.findByRole("menuitem", { name: "Connect a phone" });
  for (const scheme of ["light", "dark"]) {
    root.dataset["theme"] = scheme;
    expect(section?.scrollWidth).toBe(section?.clientWidth);
    expect(await axeViolations(view.container)).toEqual([]);
  }
  delete root.dataset["theme"];
});
