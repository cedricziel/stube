/// <reference types="vite/client" />
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, fireEvent } from "@testing-library/svelte";
import { afterEach, test, expect } from "vitest";
import moved from "../../../../../docs/calendar/pickup-moved.ics?raw";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const id = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const path = "/api/calendar/v1/events";
function open() {
  const ctx = createTestContext();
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
    return Response.json({ ical: moved, etag: '"tag"' });
  }
  const view = render(Root, {
    ctx: {
      ...ctx,
      api: { ...ctx.api, fetch: (url: string) => Promise.resolve(reply(url)) },
    },
  });
  return {
    view,
    revoke: () => {
      denied = true;
    },
  };
}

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
test("clears on denial", async () => {
  const { view, revoke } = open();
  await view.findAllByText("Practice pickup");
  revoke();
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await view.findByText("Access revoked");
  expect(view.queryByText("Practice pickup")).toBeNull();
});
