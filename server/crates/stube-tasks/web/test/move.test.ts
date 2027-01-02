import { createTestContext } from "@stube/sdk/testing";
import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, expect, test } from "vitest";
import Root from "../src/Root.svelte";

afterEach(cleanup);

const alex = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const list = (id: string, name: string, kind = "shared") => ({
  id,
  name,
  legacy: id === "shopping" ? id : null,
  revision: 1,
  kind,
  seen_by: kind === "private" ? "you" : "household",
});
const lists = [
  list("shopping", "Shopping"),
  list("trip", "Trip"),
  list("mine", "Private", "private"),
];

function open(
  route: string,
  assignee: string | null = "sam",
  phone: Record<string, boolean> = {},
  week: Record<string, boolean> = {},
) {
  const ctx = createTestContext({ session: { accountId: alex }, route });
  const items = [
    { id: "a", label: "Present", checked: false, revision: 3, ...phone },
  ];
  const chores = [
    {
      id: "b",
      title: "Bins",
      due_on: "2027-01-05",
      assignee,
      revision: 4,
      has_phone_notes: phone["has_phone_notes"],
      ...week,
    },
  ];
  const sent: { path: string; body: unknown; key: string | null }[] = [];
  /** How many moves get no answer. */
  const lost = { times: 0 };
  function fetch(path: string, init?: RequestInit) {
    if (typeof init?.body === "string") {
      const key = new Headers(init.headers).get("Idempotency-Key");
      sent.push({ path, body: JSON.parse(init.body), key });
      if (lost.times-- > 0) return Promise.reject(new TypeError("offline"));
      (path.includes("/chores/") ? chores : items).pop();
      return Promise.resolve(Response.json({ id: "new" }));
    }
    const page = path.endsWith("/lists")
      ? lists
      : path.endsWith("/members")
        ? [
            { id: "sam", display_name: "Sam", username: "sam", role: "member" },
            {
              id: alex,
              display_name: "Alex",
              username: "alex",
              role: "member",
            },
          ]
        : path.includes("/chores?")
          ? chores
          : items;
    return Promise.resolve(Response.json({ items: page, next_cursor: null }));
  }
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  // The dialog and the menu lie above the page.
  const view = within(document.body);
  async function moveTo(task: string, to: string) {
    const edit = await view.findByRole<HTMLButtonElement>("button", {
      name: "Edit " + task,
    });
    await waitFor(() => {
      expect(edit.disabled).toBe(false);
    });
    await fireEvent.click(edit);
    await fireEvent.click(
      await view.findByRole("button", { name: "Move to …" }),
    );
    await fireEvent.click(await view.findByRole("menuitem", { name: to }));
  }
  return { view, container, sent, lost, moveTo };
}

test("asks when others gain or lose sight", async () => {
  const away = open("/shopping");
  await away.moveTo("Present", "Private");
  const dialog = await away.view.findByRole("dialog");
  expect(dialog.textContent).toContain("Move “Present” to Private?");
  expect(dialog.textContent).toContain(
    "Only you will see it. It disappears for the others.",
  );
  expect(dialog.textContent).not.toContain("your task");
  expect((await axe.run(document.body)).violations.map((v) => v.id)).toEqual(
    [],
  );
  expect(away.sent).toEqual([]);
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(away.view.queryByRole("dialog")).toBeNull();
  });
  expect(away.sent).toEqual([]);
  cleanup();

  const back = open("/lists/mine");
  await back.moveTo("Present", "Trip");
  await back.view.findByText(
    "Everyone in your household except guests will see and can change it.",
  );
  await fireEvent.click(
    back.view.getByRole("button", { name: "Move to Trip" }),
  );
  await back.view.findByText("Moved “Present” to Trip.");
  expect(back.view.queryByRole("button", { name: "Edit Present" })).toBeNull();
  expect(back.sent).toMatchObject([
    {
      path: "/api/tasks/v1/shopping/a/move",
      body: { list_id: "trip", revision: 3 },
    },
  ]);
});

test("says that notes from the phone go along when others get to see them", async () => {
  const notes = "What you added on your phone, such as notes, goes with it.";
  const phone = { has_phone_notes: true };
  for (const [route, task, to, said] of [
    ["/lists/mine", "Present", "Trip", true],
    ["/lists/mine", "Bins", "Trip", true],
    ["/shopping", "Present", "Private", false],
  ] as const) {
    const { view, moveTo } = open(route, alex, phone);
    await moveTo(task, to);
    const dialog = await view.findByRole("dialog");
    expect(dialog.textContent.includes(notes)).toBe(said);
    cleanup();
  }
  // Nobody new sees them in another list of the household.
  const { view, moveTo } = open("/shopping", alex, phone);
  await moveTo("Present", "Trip");
  await view.findByText("Moved “Present” to Trip.");
});

test.each([
  [false, "Complete", "Tick it off in your reminders or calendar app."],
  [true, "Undo", "Reopen it in your reminders or calendar app."],
])(
  "says why another repeat cannot change here, done: %s",
  async (checked, word, told) => {
    const { view, container, sent } = open("/shopping", alex, {
      repeats_on_phone: true,
      checked,
    });
    const complete = await view.findByRole<HTMLInputElement>("checkbox", {
      name: "Complete Present",
      checked,
    });
    await waitFor(() => {
      expect(
        view.getByRole<HTMLButtonElement>("button", { name: "Edit Present" })
          .disabled,
      ).toBe(false);
    });
    expect(complete.disabled).toBe(true);
    const why = complete.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(why)?.textContent.trim()).toBe(told);
    const row = container.querySelector("[data-item=a]");
    if (!row) throw new Error("no row");
    await fireEvent.contextMenu(row);
    const item = await view.findByRole<HTMLButtonElement>("menuitem", {
      name: told,
    });
    expect(item.disabled).toBe(true);
    expect(view.queryByRole("menuitem", { name: word })).toBeNull();
    expect(sent).toEqual([]);
    expect((await axe.run(document.body)).violations.map((v) => v.id)).toEqual(
      [],
    );
  },
);

test("keeps a weekly task with a week that only the phone knows", async () => {
  const { view, container, sent } = open(
    "/shopping",
    "sam",
    {},
    {
      repeats_on_phone: true,
    },
  );
  const complete = await view.findByRole<HTMLInputElement>("checkbox", {
    name: /^Complete.* Bins$/,
  });
  const edit = view.getByRole<HTMLButtonElement>("button", {
    name: "Edit Bins",
  });
  await waitFor(() => {
    expect(edit.disabled).toBe(false);
  });
  expect(complete.disabled).toBe(true);
  const why = complete.getAttribute("aria-describedby") ?? "";
  expect(document.getElementById(why)?.textContent.trim()).toBe(
    "Tick it off in your reminders or calendar app.",
  );
  expect(container.querySelector("[data-item=b]")?.textContent).toContain(
    "Weekly · Sam",
  );
  await fireEvent.click(edit);
  const field = (label: string) => view.getByLabelText<HTMLInputElement>(label);
  expect(field("Name").disabled).toBe(true);
  expect(field("Due date").disabled).toBe(true);
  view.getByText("Change its name and date in your reminders or calendar app.");
  expect((await axe.run(document.body)).violations.map((v) => v.id)).toEqual(
    [],
  );
  const person = view.getByRole("combobox", { name: "Assigned to" });
  expect(document.activeElement).toBe(person);
  await fireEvent.click(person);
  await fireEvent.click(view.getByRole("option", { name: "Alex" }));
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(sent).toMatchObject([
      {
        path: "/api/tasks/v1/chores/b",
        body: {
          title: "Bins",
          due_on: "2027-01-05",
          assignee: alex,
          revision: 4,
        },
      },
    ]);
  });
  cleanup();

  const own = open("/lists/mine", alex, {}, { repeats_on_phone: true });
  const mine = await own.view.findByRole<HTMLButtonElement>("button", {
    name: "Edit Bins",
  });
  await waitFor(() => {
    expect(mine.disabled).toBe(false);
  });
  await fireEvent.click(mine);
  expect(document.activeElement?.textContent.trim()).toBe("Move to …");
});

test("asks nothing between household lists", async () => {
  const { view, sent, moveTo } = open("/shopping");
  await moveTo("Bins", "Trip");
  await view.findByText("Moved “Bins” to Trip.");
  expect(view.queryByRole("dialog")).toBeNull();
  expect(sent).toMatchObject([
    {
      path: "/api/tasks/v1/chores/b/move",
      body: { list_id: "trip", revision: 4 },
    },
  ]);
});

test("says that a weekly task becomes mine", async () => {
  const other = open("/shopping");
  await other.moveTo("Bins", "Private");
  await other.view.findByText(/It becomes your task\./);
  cleanup();
  // Nobody has it, so it goes to the one who moves it in any list.
  const nobody = open("/shopping", null);
  await nobody.moveTo("Bins", "Trip");
  await nobody.view.findByText("It becomes your task.");
  cleanup();
  const own = open("/shopping", alex);
  await own.moveTo("Bins", "Private");
  const dialog = await own.view.findByRole("dialog");
  expect(dialog.textContent).not.toContain("becomes your task");
});

test("retries the same move", async () => {
  const { view, sent, lost, moveTo } = open("/shopping");
  lost.times = 1;
  await moveTo("Present", "Trip");
  await fireEvent.click(await view.findByRole("button", { name: "Retry" }));
  await view.findByText("Moved “Present” to Trip.");
  expect(sent).toHaveLength(2);
  expect(sent[1]).toEqual(sent[0]);
  expect(sent[0]?.key).toBeTruthy();
});

test("moves only what is saved", async () => {
  const { view } = open("/shopping");
  const edit = await view.findByRole<HTMLButtonElement>("button", {
    name: "Edit Present",
  });
  await waitFor(() => {
    expect(edit.disabled).toBe(false);
  });
  await fireEvent.click(edit);
  await fireEvent.input(await view.findByLabelText("Name"), {
    target: { value: "Ring" },
  });
  await view.findByText("Save your changes before you move it.");
  expect(
    view.getByRole<HTMLButtonElement>("button", { name: "Move to …" }).disabled,
  ).toBe(true);
});
