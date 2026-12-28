/// <reference types="vite/client" />
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, fireEvent } from "@testing-library/svelte";
import { afterEach, test, expect, vi } from "vitest";
import pickup from "../../../../../docs/calendar/pickup.ics?raw";
import moved from "../../../../../docs/calendar/pickup-moved.ics?raw";
import birthday from "../../../../../docs/calendar/samples/birthday.ics?raw";
import changed from "../../../../../docs/calendar/samples/weekly-changed.ics?raw";
import oneOff from "../../../../../docs/calendar/samples/one-off.ics?raw";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const id = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const path = "/api/calendar/v1/events";
function open(ical = moved) {
  const base = createTestContext();
  let denied = false;
  function reply(url: string) {
    if (denied)
      return Response.json(
        { title: "Access revoked", type: "urn:stube:problem:forbidden" },
        {
          status: 403,
          headers: { "Content-Type": "application/problem+json" },
        },
      );
    if (url === path)
      return Response.json({ ids: ["stube:calendar:event:" + id] });
    expect(url).toBe(path + "/" + id);
    return Response.json({ ical, etag: '"tag"' });
  }
  const ctx = {
    ...base,
    api: { ...base.api, fetch: (url: string) => Promise.resolve(reply(url)) },
  };
  const view = render(Root, { ctx });
  return {
    view,
    ctx,
    revoke: () => {
      denied = true;
    },
  };
}

test("bounds imported titles and visible occurrences", async () => {
  const title = "A".repeat(4096);
  const { view } = open(
    moved.replaceAll("Practice pickup", title).replace("COUNT=3", "COUNT=520"),
  );
  await view.findByText("Moved");
  const titles = () =>
    Array.from(
      view.container.querySelectorAll("strong"),
      (el) => el.textContent,
    );
  expect(titles()).toHaveLength(40);
  expect(new Set(titles())).toEqual(new Set(["A".repeat(119) + "…"]));
  await fireEvent.click(view.getByText("Later occurrences"));
  expect(view.queryByText("Moved")).toBeNull();
  await fireEvent.click(view.getByText("Earlier occurrences"));
  expect(view.getByText("Moved")).toBeTruthy();
});

test("keeps embedded offsets independent for the same TZID", async () => {
  const shifted = moved
    .replaceAll("+0100", "+0400")
    .replaceAll("+0200", "+0500");
  for (const ical of [shifted, moved, shifted]) {
    const { view } = open(ical);
    await view.findByText("Moved");
    const times = Array.from(view.container.querySelectorAll("time"), (el) =>
      el.dateTime.slice(11, 16),
    );
    expect(times).toEqual(
      ical === shifted
        ? ["05:00", "06:00", "04:00"]
        : ["08:00", "09:00", "07:00"],
    );
    view.unmount();
  }
});

test("shows the moved pickup once", async () => {
  const { view } = open();
  expect(await view.findAllByText("Practice pickup")).toHaveLength(3);
  expect(
    Array.from(view.container.querySelectorAll("time"), (t) => t.dateTime),
  ).toEqual([
    "2027-03-21T08:00:00.000Z",
    "2027-03-28T09:00:00.000Z",
    "2027-04-04T07:00:00.000Z",
  ]);
});
test("shows events that do not repeat weekly", async () => {
  const single = open(oneOff);
  await single.view.findByText("Zahnärztin");
  const time = single.view.container.querySelector("time");
  expect(time?.dateTime).toBe("2027-03-10T13:30:00.000Z");
  expect(single.view.queryByText("Repeats")).toBeNull();
  expect(single.view.queryByText("Move")).toBeNull();
  single.view.unmount();

  const yearly = open(birthday);
  await yearly.view.findByText("Repeats");
  const day = yearly.view.container.querySelector("time");
  expect(day?.dateTime).toBe("1988-02-29");
  expect(day?.textContent).not.toMatch(/\d:\d\d/);
  yearly.view.unmount();

  const other = open(changed);
  await other.view.findByText("Swimming (other pool)");
  expect(other.view.getAllByText("Moved")).toHaveLength(2);
  other.view.unmount();

  const broken = open("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n");
  await broken.view.findByText(/1 event cannot be shown/);
});

test("clears on denial", async () => {
  const { view, revoke } = open();
  await view.findAllByText("Practice pickup");
  revoke();
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await view.findByText("Access revoked");
  expect(view.queryByText("Practice pickup")).toBeNull();
});

test.each([
  ["20270328", "2027-03-28T01:30:00.000Z"],
  ["20271031", "2027-10-31T02:30:00.000Z"],
])(
  "preserves the explicit Berlin end across DST on %s",
  async (day, expected) => {
    const { expand } = await import("../src/agenda.ts");
    const ical =
      moved.slice(0, moved.indexOf("END:VEVENT")) +
      "END:VEVENT\r\nEND:VCALENDAR\r\n";
    const result = expand(
      {
        ical: ical
          .replace("20270321T090000", day + "T013000")
          .replace("20270321T093000", day + "T033000"),
        etag: '"rev"',
      },
      "/events/id",
    );
    expect(result[0]?.end.toISOString()).toBe(expected);
    expect(result[0]?.edit?.end).toBe("03:30");
  },
);

test.each([
  ["20270328", "2027-03-28T01:30:00.000Z"],
  ["20271031", "2027-10-31T00:30:00.000Z"],
])(
  "uses the pre-transition offset for a missing or repeated Berlin time on %s",
  async (day, expected) => {
    const { expand } = await import("../src/agenda.ts");
    const ical =
      moved.slice(0, moved.indexOf("END:VEVENT")) +
      "END:VEVENT\r\nEND:VCALENDAR\r\n";
    const result = expand(
      {
        ical: ical
          .replace("20270321T090000", day + "T023000")
          .replace("20270321T093000", day + "T043000"),
        etag: '"rev"',
      },
      "/events/id",
    );
    expect(result[0]?.start.toISOString()).toBe(expected);
  },
);

test("connect_a_phone_opens_settings", async () => {
  const { view, ctx } = open();
  await fireEvent.click(await view.findByText("Connect a phone"));
  expect(ctx.calls.openModule).toEqual([
    {
      moduleId: "system:settings",
      path: "/app-passwords?connect=calendar",
    },
  ]);
  // A host that cannot open Settings says where to go instead.
  ctx.openModule = () => Promise.reject(new Error("unavailable"));
  await fireEvent.click(view.getByText("Connect a phone"));
  await vi.waitFor(() => {
    expect(ctx.calls.toast[0]?.message).toContain("Settings on the web");
  });
  // At the window limit the desktop already said why.
  ctx.calls.toast.length = 0;
  ctx.openModule = () =>
    Promise.reject(new DOMException("limit", "QuotaExceededError"));
  await fireEvent.click(view.getByText("Connect a phone"));
  await Promise.resolve();
  expect(ctx.calls.toast).toEqual([]);
});

test("connect_a_phone_needs_access", async () => {
  const { view, revoke } = open();
  revoke();
  await fireEvent.click(await view.findByText("Refresh"));
  await view.findByText("Access revoked");
  expect(view.queryByText("Connect a phone")).toBeNull();
});

test("offers no move in a zone that the file does not define", async () => {
  const { expand } = await import("../src/agenda.ts");
  const movable = (ical: string) =>
    expand({ ical, etag: '"rev"' }, "/events/id").some((day) => day.edit);
  expect(movable(pickup)).toBe(true);
  // ical.js calls such a zone "floating", which must never be written back.
  const without = pickup.replace(/BEGIN:VTIMEZONE[^]*END:VTIMEZONE\r\n/, "");
  expect(without).toContain("DTSTART;TZID=Europe/Berlin");
  for (const ical of [
    without.replaceAll("Europe/Berlin", "Europe/London"),
    without,
    pickup.replace("DTEND;TZID=Europe/Berlin", "DTEND;TZID=Europe/London"),
  ])
    expect(movable(ical)).toBe(false);
});
