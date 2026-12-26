import { fireEvent, within } from "@testing-library/dom";
import { expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  fileId,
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
  const received_at = "2021-01-01T10:00:00Z";
  const headers = { Date: "Fri, 01 Jan 2021 10:01:58 GMT" };
  const responses = [
    Response.json({ state: "unknown", received_at: null, stale: true }),
    Response.json(
      { state: "conflict", received_at, stale: false },
      { headers },
    ),
    Response.json({ state: "checked", received_at, stale: true }, { headers }),
    Response.json({ state: "pending", received_at, stale: false }, { headers }),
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
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    for (const message of [
      /No desktop report yet/,
      /^Desktop reported a conflict/,
      /^Out of date. Desktop reported a completed check/,
      /^Desktop reported pending changes/,
      /Desktop report unavailable/,
    ]) {
      fireEvent.click(check);
      await vi.advanceTimersByTimeAsync(0);
      expect(ui.getByText(message)).toBeTruthy();
      if (ui.queryByText(/^Desktop reported a conflict/)) {
        await vi.advanceTimersByTimeAsync(2000);
        expect(
          ui.getByText(/^Out of date. Desktop reported a conflict/),
        ).toBeTruthy();
      }
    }
    await vi.advanceTimersByTimeAsync(121000);
    expect(ui.queryByText(/Out of date/)).toBeNull();
    expect(ui.queryByText(/reported a conflict/)).toBeNull();
  } finally {
    vi.useRealTimers();
    await handle.unmount();
    el.remove();
  }
});

it("shows a shared document without offering the owner's desktop report", async () => {
  const trip = node(folderId(42), "Trip");
  const el = document.createElement("div");
  document.body.append(el);
  const report = vi.fn(() => problem(404, "urn:stube:problem:not-found"));
  const ctx = filesContext({
    route: `/folder/${trip.id}`,
    api: {
      ...SPACES,
      ...folder(trip, [node(fileId(43), "notes.txt")]),
      [`GET /api/files/v1/folders/${pathId(trip.id)}/sync-report`]: report,
    },
  });
  const handle = mount(el, ctx);
  try {
    const ui = within(el);
    await ui.findByText("notes.txt");
    const details = await ui.findByRole("button", { name: "Details" });
    if (details.getAttribute("aria-pressed") !== "true")
      fireEvent.click(details);
    await ui.findByRole("button", { name: "Details", pressed: true });
    expect(ui.queryByRole("button", { name: "Check desktop sync" })).toBeNull();
    expect(report).not.toHaveBeenCalled();
  } finally {
    await handle.unmount();
    el.remove();
  }
});
