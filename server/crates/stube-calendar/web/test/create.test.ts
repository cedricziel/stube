import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, fireEvent } from "@testing-library/svelte";
import { afterEach, test, expect } from "vitest";
import Root from "../src/Root.svelte";

afterEach(cleanup);

function calendar(deny = false) {
  const ctx = createTestContext();
  const writes: { path: string; init: RequestInit }[] = [];
  let ical = "",
    id = "";
  function fetch(path: string, init?: RequestInit) {
    if (init?.method === "PUT") {
      writes.push({ path, init });
      if (deny)
        return Promise.resolve(
          Response.json(
            { title: "Access revoked" },
            {
              status: 403,
              headers: { "Content-Type": "application/problem+json" },
            },
          ),
        );
      if (writes.length === 1)
        return Promise.reject(new Error("Lost response"));
      id = path.slice(path.lastIndexOf("/") + 1);
      ical = (JSON.parse(init.body as string) as { ical: string }).ical;
      return Promise.resolve(Response.json({ etag: '"revision"' }));
    }
    return Promise.resolve(
      Response.json(
        path.endsWith("/events")
          ? { ids: id ? ["stube:calendar:event:" + id] : [] }
          : { ical, etag: '"revision"' },
      ),
    );
  }
  const view = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  async function create(gap = false) {
    await fireEvent.click(await view.findByText("New event"));
    for (const [label, value] of Object.entries({
      Title: "Art, music; games",
      Date: gap ? "2027-03-28" : "2027-03-21",
      "Start (HH:MM)": gap ? "02:30" : "09:00",
      "End (HH:MM)": gap ? "03:15" : "09:30",
      Occurrences: "3",
    })) {
      await fireEvent.input(view.getByLabelText(label), { target: { value } });
    }
    await fireEvent.click(view.getByRole("combobox"));
    await fireEvent.click(view.getByRole("option", { name: "Europe/Berlin" }));
    await fireEvent.click(view.getByText("Share with household"));
  }
  return { view, create, writes };
}

test("retries the same shared series", async () => {
  const { view, create, writes } = calendar();
  await create();
  await fireEvent.click(await view.findByText("Retry save"));
  expect(await view.findAllByText("Art, music; games")).toHaveLength(3);
  expect(writes).toHaveLength(2);
  expect(writes[1]).toEqual(writes[0]);
  expect(writes[0]?.path).toMatch(
    /^\/api\/calendar\/v1\/events\/[\da-f]{8}-[\da-f]{4}-7[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/,
  );
  expect(
    new Headers(writes[0]?.init.headers).get("Idempotency-Key"),
  ).toBeTruthy();
  expect(
    Array.from(view.container.querySelectorAll("time"), (t) => t.dateTime),
  ).toEqual([
    "2027-03-21T08:00:00.000Z",
    "2027-03-28T07:00:00.000Z",
    "2027-04-04T07:00:00.000Z",
  ]);
});
test("denied creation clears the draft", async () => {
  const { view, create } = calendar(true);
  await create();
  await view.findByText("Access revoked");
  expect(view.queryByDisplayValue("Art, music; games")).toBeNull();
  expect(view.queryByText("Retry save")).toBeNull();
});

test("a clock change cannot reverse the series duration", async () => {
  const { view, create, writes } = calendar();
  await create(true);
  expect(writes).toHaveLength(0);
  await view.findByText(/clock change/);
  expect(view.getByDisplayValue("Art, music; games")).toBeTruthy();
});
