import { fireEvent, within } from "@testing-library/dom";
import { expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";

it("checks a Home folder in Files and clears the previous observation on denial", async () => {
  const trip = node(folderId(42), "Trip");
  const el = document.createElement("div");
  document.body.append(el);
  const received_at = "2026-12-01T10:00:00Z";
  const responses = [
    Response.json({ state: "unknown", received_at: null, stale: true }),
    Response.json({ state: "conflict", received_at, stale: false }),
    Response.json({ state: "checked", received_at, stale: true }),
    problem(404, "urn:stube:problem:not-found"),
  ];
  const ctx = filesContext({
    route: `/folder/${trip.id}`,
    api: {
      ...SPACES,
      ...folder(trip, [], [node(HOME, "")]),
      [`GET /api/files/v1/folders/${pathId(trip.id)}/sync-report`]: () =>
        responses.shift() ?? Response.error(),
    },
  });
  const handle = mount(el, ctx);
  try {
    const ui = within(el);
    const details = await ui.findByRole("button", { name: "Details" });
    if (details.getAttribute("aria-pressed") !== "true")
      fireEvent.click(details);
    const check = await ui.findByRole("button", { name: "Check desktop sync" });
    for (const message of [
      /No desktop report yet/,
      /Desktop reported a conflict/,
      /Out of date/,
      /Desktop report unavailable/,
    ]) {
      fireEvent.click(check);
      await ui.findByText(message);
    }
    expect(ui.queryByText(/Out of date/)).toBeNull();
    expect(ui.queryByText(/reported a conflict/)).toBeNull();
  } finally {
    await handle.unmount();
    el.remove();
  }
});
