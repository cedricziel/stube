import {
  fireEvent,
  waitFor,
  within,
  type BoundFunctions,
  type queries,
} from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { pathId } from "../src/api.ts";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";

type Screen = BoundFunctions<typeof queries>;

const TRIP = node(folderId(42), "Trip");
const LIST = `GET /api/files/v1/folders/${pathId(TRIP.id)}/sync-pairings`;
const mac = (tail: string): string => `0190aa00-0000-7000-8000-000000${tail}`;
const stopOf = (id: string): string =>
  `POST /api/files/v1/folders/${pathId(TRIP.id)}/sync-pairings/${id}/stop`;

const NOW = "Fri, 01 Jan 2021 10:00:00 GMT";
const row = (
  id: string,
  label: string,
  received_at: string,
  state = "reported",
  stale = false,
) => ({ pairing_id: id, label, received_at, state, stale });
const HOME_MAC = row(mac("abc123"), "home", "2021-01-01T09:59:30Z");
const WORK_MAC = row(
  mac("def456"),
  "work",
  "2021-01-01T09:57:00Z",
  "reported",
  true,
);
const list = (...items: unknown[]) =>
  Response.json({ items }, { headers: { Date: NOW } });

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  vi.useRealTimers();
  for (const off of cleanup.splice(0).reverse()) await off();
  document.body.replaceChildren();
});

/** Files on the Trip folder, its details open and the desktop sync check pressed. */
async function check(api: Record<string, unknown>) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${TRIP.id}`,
    api: { ...SPACES, ...folder(TRIP, [], [node(HOME, "")]), ...api },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const ui = within(el);
  const details = await ui.findByRole("button", { name: "Details" });
  if (details.getAttribute("aria-pressed") !== "true") fireEvent.click(details);
  const button = await ui.findByRole("button", { name: "Check desktop sync" });
  fireEvent.click(button);
  return { el, ui, ctx, button };
}

const macs = (ui: Screen) =>
  ui.queryByRole("list", { name: "Macs for this folder" });
function listed(ui: Screen): HTMLElement {
  const found = macs(ui);
  if (!found) throw new Error("no list of Macs");
  return found;
}
const item = (ui: Screen, name: string): HTMLElement => {
  const found = within(listed(ui))
    .getAllByRole("listitem")
    .find((li) => li.textContent.includes(name));
  if (!found) throw new Error(`no ${name}`);
  return found;
};
/** A row's words as a screen shows them, with source line breaks collapsed. */
const said = (ui: Screen, name: string): string =>
  item(ui, name).textContent.replace(/\s+/g, " ");
const stopButton = (ui: Screen, name: string) =>
  ui.findByRole("button", { name: `Stop syncing ${name}` });
const dialog = (el: HTMLElement) =>
  el.querySelector<HTMLDialogElement>("dialog[open]");
const asked = (el: HTMLElement) =>
  waitFor(() => {
    const open = dialog(el);
    if (!open) throw new Error("no confirmation");
    return open;
  });

describe("Mac pairings in folder details", () => {
  it("phone_selects_work_mac_by_label", async () => {
    const posts: string[] = [];
    let state = "reported";
    const { el, ui } = await check({
      [LIST]: () => list(HOME_MAC, { ...WORK_MAC, state }),
      [stopOf(WORK_MAC.pairing_id)]: () => {
        posts.push("work");
        state = "stop_requested";
        return Response.json({ state });
      },
      [stopOf(HOME_MAC.pairing_id)]: () => {
        posts.push("home");
        return Response.json({ state: "stop_requested" });
      },
    });
    const work = await stopButton(ui, "Work Mac · DEF456");
    expect(said(ui, "Home Mac")).toContain("ABC123");
    // Nothing is chosen for the person.
    expect(dialog(el)).toBeNull();
    expect(await axeViolations(el)).toEqual([]);

    fireEvent.click(work);
    const confirm = await asked(el);
    expect(confirm.textContent).toContain("Work Mac · DEF456");
    expect(confirm.textContent).toContain("Trip");
    expect(confirm.textContent).toMatch(/keeps its copies/);
    expect(confirm.textContent).toMatch(/may keep syncing until it receives/);
    expect(confirm.textContent).toMatch(/Sessions and devices/);
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Stop syncing" }),
    );

    await waitFor(() => {
      expect(said(ui, "Work Mac")).toMatch(/Stop requested/);
    });
    expect(said(ui, "Work Mac")).toMatch(
      /may keep syncing until it checks in/i,
    );
    expect(said(ui, "Work Mac")).not.toMatch(/Stopped\./);
    expect(
      ui.queryByRole("button", { name: /Stop syncing Work Mac/ }),
    ).toBeNull();
    expect(said(ui, "Home Mac")).not.toMatch(/Stop requested/);
    expect(posts).toEqual(["work"]);
    const details = ui.getByRole("complementary", { name: "Details" });
    expect(details.textContent).not.toMatch(/in sync|is off|offline/i);
  });

  it("shows stopped apart from requested, and unknown presets as Other", async () => {
    const { ui } = await check({
      [LIST]: list(
        { ...HOME_MAC, state: "stopped" },
        { ...WORK_MAC, label: "somethingElse" },
      ),
    });
    await stopButton(ui, "Other Mac · DEF456");
    expect(said(ui, "Home Mac")).toMatch(
      /Stopped\. This Mac reported the disconnect and keeps its copies/,
    );
    expect(said(ui, "Home Mac")).not.toMatch(/Stop requested/);
    expect(ui.queryByRole("button", { name: /Stop syncing Home/ })).toBeNull();
  });

  it("two_mac_codes_age_independently", async () => {
    vi.useFakeTimers({
      toFake: ["setInterval", "clearInterval", "performance"],
    });
    const { ui } = await check({ [LIST]: list(HOME_MAC, WORK_MAC) });
    await stopButton(ui, "Home Mac · ABC123");
    expect(said(ui, "Home Mac")).toContain(
      "Last contact less than a minute ago.",
    );
    expect(said(ui, "Home Mac")).not.toContain("No recent contact");
    expect(said(ui, "Work Mac")).toContain(
      "No recent contact. Last contact 3 minutes ago.",
    );

    await vi.advanceTimersByTimeAsync(60_000);
    expect(said(ui, "Home Mac")).toContain("Last contact 1 minute ago.");
    expect(said(ui, "Home Mac")).not.toContain("No recent contact");
    expect(said(ui, "Work Mac")).toContain("4 minutes ago");

    // The Home Mac passes two minutes on its own clock.
    await vi.advanceTimersByTimeAsync(30_000);
    expect(said(ui, "Home Mac")).toContain(
      "No recent contact. Last contact 2 minutes ago.",
    );
  });

  it("repeats a label and shows the full ID when two codes collide", async () => {
    const first = row(mac("abc123"), "work", HOME_MAC.received_at);
    const second = row(
      "0190bb00-0000-7000-8000-000000abc123",
      "work",
      HOME_MAC.received_at,
    );
    const { ui } = await check({ [LIST]: list(first, second, WORK_MAC) });
    await stopButton(ui, `Work Mac · ${first.pairing_id}`);
    await stopButton(ui, `Work Mac · ${second.pairing_id}`);
    await stopButton(ui, "Work Mac · DEF456");
  });

  it("cancel_or_stop_only_selected_mac", async () => {
    const sent: { id: string; key: string | null; body: string }[] = [];
    let home = "reported";
    const answer = async (request: Request) => {
      const id = request.url.split("/").at(-2) ?? "";
      sent.push({
        id,
        key: request.headers.get("Idempotency-Key"),
        body: await request.text(),
      });
      home = "stop_requested";
      return Response.json({ state: home });
    };
    const { el, ui } = await check({
      [LIST]: () => list({ ...HOME_MAC, state: home }, WORK_MAC),
      [stopOf(HOME_MAC.pairing_id)]: answer,
      [stopOf(WORK_MAC.pairing_id)]: answer,
    });
    const work = await stopButton(ui, "Work Mac · DEF456");
    work.focus();
    fireEvent.click(work);
    let confirm = await asked(el);
    // Cancel comes first, so it is what a browser focuses; the Hub test proves it.
    expect(
      within(confirm)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Cancel", "Stop syncing"]);
    fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(dialog(el)).toBeNull();
    });
    expect(sent).toEqual([]);
    expect(document.activeElement).toBe(work);

    fireEvent.click(await stopButton(ui, "Home Mac · ABC123"));
    confirm = await asked(el);
    expect(confirm.textContent).toContain("Home Mac · ABC123");
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Stop syncing" }),
    );
    await waitFor(() => {
      expect(said(ui, "Home Mac")).toMatch(/Stop requested/);
    });
    expect(sent).toEqual([
      {
        id: HOME_MAC.pairing_id,
        key: expect.stringMatching(/^"[0-9a-f-]{36}"$/) as string,
        body: "",
      },
    ]);
    await stopButton(ui, "Work Mac · DEF456");
    expect(ui.getByText("Stop requested for Home Mac · ABC123.")).toBeTruthy();
  });

  it("lost_stop_reply_reloads_without_resend", async () => {
    const keys: (string | null)[] = [];
    let reads = 0;
    const replies = [
      () => {
        throw new TypeError("connection lost");
      },
      () => problem(503, "about:blank"),
      () => problem(404, "urn:stube:problem:not-found"),
      () => Response.json({ state: "stop_requested" }),
    ];
    const { el, ui, button } = await check({
      [LIST]: () => {
        reads += 1;
        return list(WORK_MAC);
      },
      [stopOf(WORK_MAC.pairing_id)]: (request: Request) => {
        keys.push(request.headers.get("Idempotency-Key"));
        return (replies.shift() ?? Response.error)();
      },
    });
    const stop = async () => {
      const before = keys.length;
      const readsBefore = reads;
      fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
      const confirm = await asked(el);
      fireEvent.click(
        within(confirm).getByRole("button", { name: "Stop syncing" }),
      );
      await waitFor(() => {
        expect(keys.length).toBe(before + 1);
        expect(reads).toBe(readsBefore + 1);
      });
      await waitFor(() => {
        expect(button.hasAttribute("disabled")).toBe(false);
      });
    };

    await stop();
    // Reloaded, nothing sent again, and no success is claimed.
    expect(keys.length).toBe(1);
    expect(ui.getByText(/Could not confirm the stop/)).toBeTruthy();
    expect(ui.queryByText(/Stop requested/)).toBeNull();
    await stop();
    await stop();
    await stop();
    const [lost, unavailable, gone, afterGone] = keys;
    expect(unavailable).toBe(lost);
    expect(gone).toBe(lost);
    expect(afterGone).not.toBe(gone);
  });

  it("keeps the attempt's key when the details are closed and opened again", async () => {
    const keys: (string | null)[] = [];
    const { el, ui } = await check({
      [LIST]: () => list(WORK_MAC),
      [stopOf(WORK_MAC.pairing_id)]: (request: Request) => {
        keys.push(request.headers.get("Idempotency-Key"));
        throw new TypeError("connection lost");
      },
    });
    const stop = async () => {
      const before = keys.length;
      fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
      const confirm = await asked(el);
      fireEvent.click(
        within(confirm).getByRole("button", { name: "Stop syncing" }),
      );
      await waitFor(() => {
        expect(keys.length).toBe(before + 1);
      });
    };
    await stop();
    fireEvent.click(ui.getByRole("button", { name: "Close details" }));
    fireEvent.click(ui.getByRole("button", { name: "Details" }));
    fireEvent.click(
      await ui.findByRole("button", { name: "Check desktop sync" }),
    );
    await stop();
    expect(keys[1]).toBe(keys[0]);
  });

  it.each([
    [401, "urn:stube:problem:unauthenticated"],
    [403, "urn:stube:problem:forbidden"],
    [404, "urn:stube:problem:not-found"],
  ])(
    "denied_or_switched_home_clears_rows: a %i refresh",
    async (status, type) => {
      let allowed = true;
      const { el, ui, button } = await check({
        [LIST]: () => (allowed ? list(WORK_MAC) : problem(status, type)),
      });
      fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
      expect(dialog(el)).not.toBeNull();
      allowed = false;
      fireEvent.click(button);
      // At once, before the answer: an earlier answer is not shown as current.
      expect(macs(ui)).toBeNull();
      expect(dialog(el)).toBeNull();
      expect(await ui.findByText("Mac list unavailable.")).toBeTruthy();
    },
  );

  it("denied_or_switched_home_clears_rows: a refused stop", async () => {
    let allowed = true;
    const { el, ui } = await check({
      [LIST]: () =>
        allowed ? list(WORK_MAC) : problem(404, "urn:stube:problem:not-found"),
      [stopOf(WORK_MAC.pairing_id)]: () => {
        allowed = false;
        return problem(404, "urn:stube:problem:not-found");
      },
    });
    fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
    const confirm = await asked(el);
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Stop syncing" }),
    );
    await ui.findByText("Mac list unavailable.");
    expect(macs(ui)).toBeNull();
    expect(ui.queryByText(/Stop requested/)).toBeNull();
  });

  it("denied_or_switched_home_clears_rows: the session ends and a late answer is dropped", async () => {
    let release: (answer: Response) => void = () => undefined;
    let held = false;
    const { ui, ctx, button } = await check({
      [LIST]: () =>
        held
          ? new Promise<Response>((resolve) => (release = resolve))
          : list(WORK_MAC),
    });
    await stopButton(ui, "Work Mac · DEF456");
    held = true;
    fireEvent.click(button);
    ctx.window.close();
    await waitFor(() => {
      expect(ctx.signal.aborted).toBe(true);
    });
    release(list(WORK_MAC));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(macs(ui)).toBeNull();
  });

  it("denied_or_switched_home_clears_rows: the session ends with a confirmation open", async () => {
    const { el, ui, ctx } = await check({ [LIST]: () => list(WORK_MAC) });
    fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
    await asked(el);
    ctx.window.close();
    await waitFor(() => {
      expect(macs(ui)).toBeNull();
      expect(dialog(el)).toBeNull();
    });
  });

  it("keeps Files shortcuts out of an open confirmation", async () => {
    const { el, ui } = await check({ [LIST]: () => list(WORK_MAC) });
    fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
    const confirm = await asked(el);
    const cancel = within(confirm).getByRole("button", { name: "Cancel" });
    // `fireEvent` answers false when a shortcut took the key.
    expect(fireEvent.keyDown(cancel, { key: "/" })).toBe(true);
    expect(fireEvent.keyDown(cancel, { key: "F6" })).toBe(true);
    expect(
      fireEvent.keyDown(cancel, { key: "N", ctrlKey: true, shiftKey: true }),
    ).toBe(true);
    expect(dialog(el)).toBe(confirm);
  });

  it("keeps a key per Mac, and through a conflict", async () => {
    const home: (string | null)[] = [];
    const work: (string | null)[] = [];
    const conflict = (keys: (string | null)[]) => (request: Request) => {
      keys.push(request.headers.get("Idempotency-Key"));
      return problem(409, "about:blank");
    };
    const { el, ui } = await check({
      [LIST]: () => list(HOME_MAC, WORK_MAC),
      [stopOf(HOME_MAC.pairing_id)]: conflict(home),
      [stopOf(WORK_MAC.pairing_id)]: conflict(work),
    });
    for (const name of ["Work Mac · DEF456", "Home Mac · ABC123"]) {
      for (let round = 0; round < 2; round += 1) {
        const button = await waitFor(() => {
          const found = ui.getByRole("button", {
            name: `Stop syncing ${name}`,
          });
          expect(found.hasAttribute("disabled")).toBe(false);
          return found;
        });
        fireEvent.click(button);
        const confirm = await asked(el);
        fireEvent.click(
          within(confirm).getByRole("button", { name: "Stop syncing" }),
        );
        await ui.findByText(`Could not confirm the stop for ${name}.`, {
          exact: false,
        });
      }
    }
    expect(work).toHaveLength(2);
    expect(home).toHaveLength(2);
    expect(work[1]).toBe(work[0]);
    expect(home[1]).toBe(home[0]);
    expect(home[0]).not.toBe(work[0]);
  });

  it("says a stop is being sent, and leaves focus that moved elsewhere", async () => {
    let release: (answer: Response) => void = () => undefined;
    const { el, ui } = await check({
      [LIST]: () => list(WORK_MAC),
      [stopOf(WORK_MAC.pairing_id)]: () =>
        new Promise<Response>((resolve) => (release = resolve)),
    });
    // The shell hosts a module in a shadow root; other windows are outside it.
    const host = document.createElement("div");
    document.body.append(host);
    host.attachShadow({ mode: "open" }).append(el);
    const elsewhere = document.createElement("input");
    document.body.append(elsewhere);

    fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
    const confirm = await asked(el);
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Stop syncing" }),
    );
    await ui.findByText("Asking Work Mac · DEF456 to stop…");
    elsewhere.focus();
    release(Response.json({ state: "stop_requested" }));
    await ui.findByText("Stop requested for Work Mac · DEF456.");
    await stopButton(ui, "Work Mac · DEF456");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(document.activeElement).toBe(elsewhere);
  });

  it("ages a report by the time the device slept", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
    const { ui } = await check({ [LIST]: list(HOME_MAC) });
    await stopButton(ui, "Home Mac · ABC123");
    // The monotonic clock stands still in sleep; the wall clock does not.
    vi.setSystemTime(Date.now() + 3_600_000);
    await vi.advanceTimersByTimeAsync(1000);
    expect(said(ui, "Home Mac")).toContain(
      "No recent contact. Last contact 1 hour ago.",
    );
  });

  // A server from before the stop route lists Macs but cannot stop one.
  it.each([
    [404, "urn:stube:problem:not-found"],
    [405, "about:blank"],
  ])("a %i stop is a clear failure, never requested", async (status, type) => {
    const { el, ui } = await check({
      [LIST]: () => list(WORK_MAC),
      [stopOf(WORK_MAC.pairing_id)]: () => problem(status, type),
    });
    fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
    const confirm = await asked(el);
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Stop syncing" }),
    );
    const failure = await ui.findByText(
      "The server refused the request to stop Work Mac · DEF456. Check its state before you try again.",
    );
    expect(failure.classList.contains("hidden")).toBe(false);
    await stopButton(ui, "Work Mac · DEF456");
    expect(ui.queryByText(/Stop requested/)).toBeNull();
  });

  it("writes the accepted stop out when the reload cannot show it", async () => {
    let gone = false;
    const { el, ui } = await check({
      [LIST]: () => (gone ? Response.error() : list(WORK_MAC)),
      [stopOf(WORK_MAC.pairing_id)]: () => {
        gone = true;
        return Response.json({ state: "stop_requested" });
      },
    });
    fireEvent.click(await stopButton(ui, "Work Mac · DEF456"));
    const confirm = await asked(el);
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Stop syncing" }),
    );
    await ui.findByText("Mac list unavailable.");
    const said = ui.getByText("Stop requested for Work Mac · DEF456.");
    expect(said.classList.contains("hidden")).toBe(false);
  });

  it("says when no Mac reported, and when the server has no list", async () => {
    const empty = await check({ [LIST]: list() });
    expect(
      await empty.ui.findByText("No Mac has reported for this folder."),
    ).toBeTruthy();
    for (const off of cleanup.splice(0)) await off();
    document.body.replaceChildren();
    // An older server answers 404 for the unknown route.
    const older = await check({});
    expect(await older.ui.findByText("Mac list unavailable.")).toBeTruthy();
    expect(macs(older.ui)).toBeNull();
  });
});
