import "../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../web/packages/tokens/dist/typography.css";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import Root from "../src/Root.svelte";

afterEach(async () => {
  cleanup();
  document.body.removeAttribute("style");
  await page.viewport(360, 740);
});

const names = ["Milk", "Bread", "Eggs", "Salt", "Jam"];

/** A shopping list whose server answers a change only when `reply` says so. */
async function shop() {
  await page.viewport(390, 740);
  document.body.style.margin = "0";
  const items = names.map((label) => ({
    id: label.toLowerCase(),
    label,
    checked: false,
    revision: 1,
  }));
  const trip = [{ id: "tent", label: "Tent", checked: false, revision: 1 }];
  const sent: { id: string; key: string; body: object }[] = [];
  const open: ((status: number) => void)[] = [];
  const reads = { count: 0 };
  const fetch = (path: string, init?: RequestInit) => {
    if (init?.method === "PUT") {
      const id = path.split("/").at(-2) ?? "";
      const body = JSON.parse(init.body as string) as { checked: boolean };
      const key = new Headers(init.headers).get("Idempotency-Key") ?? "";
      sent.push({ id, key, body });
      return new Promise<Response>((resolve, reject) => {
        open.push((status) => {
          if (!status) {
            reject(new TypeError("Failed to fetch"));
            return;
          }
          const item = [...items, ...trip].find((one) => one.id === id);
          if (status === 200 && item) {
            item.checked = body.checked;
            item.revision++;
          }
          resolve(Response.json(status === 200 ? item : {}, { status }));
        });
      });
    }
    if (path.includes("/shopping?")) reads.count++;
    return Promise.resolve(
      Response.json({
        items: path.includes("/shopping?")
          ? (path.includes("list_id=s") ? items : trip).map((item) => ({
              ...item,
            }))
          : path.includes("/lists") && !path.includes("deleted")
            ? [
                { id: "s", name: "Shopping", legacy: "shopping", revision: 1 },
                { id: "t", name: "Trip", legacy: null, revision: 1 },
              ]
            : [],
        next_cursor: null,
      }),
    );
  };
  const ctx = createTestContext({ route: "/shopping" });
  const api = { ...ctx.api, fetch };
  const { container, unmount } = render(Root, { ctx: { ...ctx, api } });
  const view = within(container);
  const box = (name: string) =>
    view.getByRole<HTMLInputElement>("checkbox", { name: `Complete ${name}` });
  await view.findByText("Jam");
  await waitFor(() => {
    expect(box("Milk").disabled).toBe(false);
  });
  /** Answers the change that waits longest, with a status, or loses the reply. */
  const reply = async (status = 200) => {
    await waitFor(() => {
      expect(open.length).toBeGreaterThan(0);
    });
    open.shift()?.(status);
  };
  const tops = () =>
    names.map((name) => view.getByText(name).getBoundingClientRect().top);
  const ticked = () => names.filter((name) => box(name).checked);
  const toasts = ctx.calls.toast;
  /** As the shell does: the page lives on without the window. */
  const close = () => {
    unmount();
    ctx.window.close();
  };
  /** Another window of the same page. */
  const openAgain = () =>
    within(
      render(Root, {
        ctx: { ...createTestContext({ route: "/shopping" }), api },
      }).container,
    );
  return {
    view,
    box,
    sent,
    reply,
    reads,
    tops,
    ticked,
    toasts,
    close,
    openAgain,
  };
}
/** Whether the browser asks before the page goes. */
function asks() {
  const event = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented;
}
const ids = (sent: { id: string }[]) => sent.map(({ id }) => id);

test("five_quick_ticks_are_all_taken_and_sent_one_after_another", async () => {
  const { view, box, sent, reply, reads, tops, ticked } = await shop();
  const before = reads.count;
  const places = tops();
  for (const name of names) {
    await userEvent.click(box(name));
    expect(box(name).checked).toBe(true);
  }
  expect(ticked()).toEqual(names);
  expect(ids(sent)).toEqual(["milk"]);
  for (let n = 1; n < names.length; n++) await reply();
  await waitFor(() => {
    expect(ids(sent)).toEqual(names.map((name) => name.toLowerCase()));
  });
  // Nothing has moved, and nothing was read again yet.
  expect(tops()).toEqual(places);
  expect(reads.count).toBe(before);
  expect(new Set(sent.map(({ key }) => key)).size).toBe(5);

  await reply();
  await view.findByText("Completed (5)");
  expect(reads.count).toBe(before + 1);
});

test("a_refused_tick_goes_back_alone_and_is_named", async () => {
  const { view, box, reply, ticked } = await shop();
  for (const name of ["Milk", "Bread", "Eggs"])
    await userEvent.click(box(name));
  await reply();
  await reply(409);
  await waitFor(() => {
    expect(ticked()).toEqual(["Milk", "Eggs"]);
  });
  await reply();
  await view.findByText("Completed (2)");
  expect(ticked()).toEqual(["Milk", "Eggs"]);
  view.getByText(/^“Bread”: This list changed/);
});

test("the_others_wait_while_a_reply_is_lost", async () => {
  const { view, box, sent, reply, ticked } = await shop();
  for (const name of ["Milk", "Bread", "Eggs"])
    await userEvent.click(box(name));
  await reply(0);
  await view.findByText(
    /Couldn’t confirm the change to “Milk”. 2 more changes wait\./,
  );
  expect(ticked()).toEqual(["Bread", "Eggs"]);
  expect(ids(sent)).toEqual(["milk"]);

  await userEvent.click(view.getByRole("button", { name: "Retry" }));
  for (let n = 0; n < 3; n++) await reply();
  await view.findByText("Completed (3)");
  expect(ids(sent)).toEqual(["milk", "milk", "bread", "eggs"]);
  expect(sent[1]).toEqual(sent[0]);
});

test("a_tick_that_still_waits_can_be_taken_back", async () => {
  const { view, box, sent, reply } = await shop();
  for (const name of ["Milk", "Bread"]) await userEvent.click(box(name));
  await userEvent.click(box("Bread"));
  expect(box("Bread").checked).toBe(false);
  await reply();
  await view.findByText("Completed (1)");
  expect(ids(sent)).toEqual(["milk"]);
});

test("a_finished_tick_can_be_taken_back_before_its_row_moves", async () => {
  const { box, sent, reply, view } = await shop();
  await userEvent.click(box("Milk"));
  await reply();
  await waitFor(() => {
    expect(box("Milk").ariaDisabled).not.toBe("true");
  });
  await userEvent.click(box("Milk"));
  expect(sent[1]?.body).toEqual({ checked: false, revision: 2 });
  await reply();
  await new Promise((resolve) => setTimeout(resolve, 900));
  expect(box("Milk").checked).toBe(false);
  expect(view.queryByText(/^Completed/)).toBeNull();
});

test("the_keyboard_stays_at_its_place_in_the_list", async () => {
  const { view, box, reply } = await shop();
  box("Bread").focus();
  await userEvent.keyboard(" ");
  expect(document.activeElement).toBe(box("Bread"));
  await reply();
  await view.findByText("Completed (1)");
  await waitFor(() => {
    expect(document.activeElement).toBe(box("Eggs"));
  });
  // The last one of the list leaves the one before it.
  box("Jam").focus();
  await userEvent.keyboard(" ");
  await reply();
  await view.findByText("Completed (2)");
  await waitFor(() => {
    expect(document.activeElement).toBe(box("Salt"));
  });
});

test("closing_the_window_still_sends_the_ticks_that_wait", async () => {
  const { box, sent, reply, toasts, close } = await shop();
  expect(asks()).toBe(false);
  for (const name of ["Milk", "Bread", "Eggs"])
    await userEvent.click(box(name));
  close();
  expect(asks()).toBe(true);
  await reply();
  await reply(409);
  await waitFor(() => {
    expect(ids(sent)).toEqual(["milk", "bread", "eggs"]);
  });
  expect(asks()).toBe(true);
  await reply();
  await waitFor(() => {
    expect(asks()).toBe(false);
  });
  expect(toasts).toEqual([
    {
      message: expect.stringMatching(/^“Bread”: This list changed/) as string,
      opts: { kind: "error" },
    },
  ]);
});

test("a_lost_reply_after_closing_can_be_sent_again_from_its_toast", async () => {
  const { box, sent, reply, toasts, close } = await shop();
  for (const name of ["Milk", "Bread"]) await userEvent.click(box(name));
  close();
  await reply(0);
  await waitFor(() => {
    expect(toasts[0]?.message).toBe(
      "Couldn’t confirm the change to “Milk”. 1 more change waits.",
    );
  });
  expect(ids(sent)).toEqual(["milk"]);
  expect(toasts[0]?.opts?.action?.label).toBe("Retry");
  toasts[0]?.opts?.action?.run();
  await reply();
  await reply();
  await waitFor(() => {
    expect(asks()).toBe(false);
  });
  expect(ids(sent)).toEqual(["milk", "milk", "bread"]);
  expect(sent[1]).toEqual(sent[0]);
});

test("without_a_sign_in_the_ticks_that_wait_stop", async () => {
  const { box, sent, reply, toasts, close } = await shop();
  for (const name of ["Milk", "Bread"]) await userEvent.click(box(name));
  close();
  await reply(401);
  await waitFor(() => {
    expect(asks()).toBe(false);
  });
  expect(toasts.map(({ message }) => message)).toEqual([
    "“Milk, Bread”: You cannot do this any more, so nothing was changed.",
  ]);
  expect(ids(sent)).toEqual(["milk"]);
});

test("a_window_opened_again_shows_the_ticks_that_wait", async () => {
  const { box, reply, toasts, close, openAgain } = await shop();
  for (const name of ["Milk", "Bread"]) await userEvent.click(box(name));
  close();
  const view = openAgain();
  const bread = await view.findByRole<HTMLInputElement>("checkbox", {
    name: "Complete Bread",
  });
  expect(bread.checked).toBe(true);
  await reply();
  await reply();
  await view.findByText("Completed (2)");
  expect(toasts).toEqual([]);
});

test.each([0, 1])(
  "a_tap_on_another_list_works_with_%i_ticks_still_waiting",
  async (waiting) => {
    const { view, box, sent, reply, ticked } = await shop();
    for (const name of ["Milk", "Bread"].slice(0, waiting + 1))
      await userEvent.click(box(name));
    await reply();
    await waitFor(() => {
      expect(sent).toHaveLength(waiting + 1);
      expect(box("Milk").ariaDisabled).not.toBe("true");
    });
    const choose = async (name: string) => {
      await userEvent.click(view.getByRole("combobox"));
      await userEvent.click(view.getByRole("option", { name }));
    };
    await choose("Trip");
    await view.findByText("Tent", undefined, { timeout: 400 });
    if (!waiting) return;
    await userEvent.click(box("Tent"));
    // Back where the last one is still on its way.
    await choose("Shopping");
    await view.findByText("Jam");
    expect(ticked()).toEqual(["Milk", "Bread"]);
    await reply();
    await waitFor(() => {
      expect(ids(sent)).toEqual(["milk", "bread", "tent"]);
    });
    await reply();
    await view.findByText("Completed (2)");
  },
);
