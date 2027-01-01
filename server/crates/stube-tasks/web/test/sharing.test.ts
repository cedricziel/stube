import { createTestContext } from "@stube/sdk/testing";
import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, beforeAll, expect, test } from "vitest";
import { page } from "vitest/browser";
import Root from "../src/Root.svelte";
import { press as press_, offered } from "./more.ts";

const account = (end: string) =>
  "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b" + end;
const [ME, ANNA, BERT] = [account("20"), account("21"), account("22")];
const SHARE = "stube:core:share:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b99";
const HOUSE = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b30";
const shopping = {
  id: "shopping",
  name: "Shopping",
  legacy: "shopping",
  revision: 1,
  kind: "shared",
  seen_by: "household",
  can_change: true,
};
const mine = {
  ...shopping,
  id: "mine",
  name: "Private",
  legacy: null,
  kind: "private",
  seen_by: "you",
};
const own = {
  ...mine,
  id: HOUSE,
  name: "Move house",
  kind: "added",
  owner: ME,
  tasks: 12,
  deletable: true,
};
const others = { ...own, owner: ANNA, seen_by: "people", deletable: false };

// The sharing panel fetches its body when first drawn. On a busy machine that takes longer than a
// test waits for an element.
beforeAll(async () => {
  await import("../../../../../web/packages/ui/src/SharePanelBody.svelte");
}, 60_000);
afterEach(async () => {
  cleanup();
  document.body.replaceChildren();
  await page.viewport(360, 740);
});

/** "Move house" with two tasks in it, a household with Anna and Bert, and the core's shares. */
function start(list: object, route = "/lists/" + HOUSE) {
  const ctx = createTestContext({ session: { accountId: ME }, route });
  const state = {
    lists: [shopping, mine, list] as object[],
    refuse: undefined as number | undefined,
    sent: [] as [string, string, unknown][],
  };
  const share = (subject: string, role = "viewer") => ({
    id: SHARE,
    etag: '"1"',
    subject,
    role,
    object: {
      id: "stube:tasks:added:" + HOUSE,
      type: "tasks/added",
      title: "Move house",
    },
    expires_at: null,
    created_at: "2027-03-01T10:00:00Z",
    created_by: ANNA,
  });
  const shares =
    "seen_by" in list && "owner" in list && list.owner === ANNA
      ? [share(ME)]
      : [];
  function answer(path: string, method: string, body: unknown) {
    const items = (items: unknown) =>
      Response.json({ items, next_cursor: null });
    if (method !== "GET" && !path.endsWith("/authz/check")) {
      state.sent.push([method, path, body]);
      if (state.refuse)
        return Response.json(
          {
            type: "urn:stube:problem:forbidden",
            title: "Forbidden",
            status: state.refuse,
            errors:
              state.refuse === 400
                ? [{ pointer: "/assignee", detail: "" }]
                : [],
          },
          {
            status: state.refuse,
            headers: { "content-type": "application/problem+json" },
          },
        );
      if (method === "DELETE") return new Response(null, { status: 204 });
      return Response.json(share(ANNA), { status: 201 });
    }
    if (path.endsWith("/authz/check")) return Response.json({ allowed: true });
    if (path.startsWith("/api/v1/household/members"))
      return items(
        [
          [ME, "Me"],
          [ANNA, "Anna"],
          [BERT, "Bert"],
        ].map(([id, display_name]) => ({
          id,
          display_name,
          username: display_name,
          role: "member",
        })),
      );
    if (path.startsWith("/api/v1/shares")) return items(shares);
    if (path.includes("deleted=true")) return items([]);
    if (path.endsWith("/lists")) return items(state.lists);
    if (path.includes("/shopping?"))
      return items([
        {
          id: "boxes",
          label: "Boxes",
          checked: false,
          revision: 1,
          has_phone_notes: true,
        },
        { id: "van", label: "Van", checked: true, revision: 1 },
        {
          id: "keys",
          label: "Keys",
          checked: false,
          revision: 1,
          repeats_on_phone: true,
        },
      ]);
    if (path.includes("/chores?"))
      return items([
        {
          id: "bins",
          title: "Bins",
          due_on: "2027-01-05",
          assignee: BERT,
          revision: 1,
        },
      ]);
    return items([]);
  }
  const { container } = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string, init?: RequestInit) =>
          Promise.resolve(
            answer(
              path,
              init?.method ?? "GET",
              typeof init?.body === "string"
                ? JSON.parse(init.body)
                : undefined,
            ),
          ),
      },
    },
  });
  const view = within(document.body);
  const press = (name: string | RegExp) => press_(view, name);
  const dialog = async () => within(await view.findByRole("dialog"));
  return { view, container, state, press, dialog, ctx };
}
const sound = async (container: Element) => {
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
};

test("names who gains sight and how many", async () => {
  const { view, container, state, press, dialog } = start(own);
  await view.findByText("Only you can see and edit the tasks in this list.");
  await press("Share");
  const asked = await dialog();
  const choose = async (who: string) => {
    await fireEvent.click(
      await asked.findByRole("combobox", { name: "Share with" }),
    );
    await fireEvent.click(await view.findByRole("option", { name: who }));
    await fireEvent.click(
      asked.getAllByRole("button", { name: "Share" }).at(-1) ?? container,
    );
  };
  await choose("Anna");
  await asked.findByText("Anna will see all 12 tasks in “Move house”.");
  expect(asked.queryByRole("button", { name: "Done" })).toBeNull();
  await sound(document.body);
  await fireEvent.click(asked.getByRole("button", { name: "Cancel" }));
  await choose("Everyone in the household");
  await asked.findByText(
    "Everyone in your household except guests will see all 12 tasks in “Move house”, and people who join later too.",
  );
  expect(state.sent).toEqual([]);
  state.lists[2] = { ...own, seen_by: "household" };
  await fireEvent.click(
    asked.getAllByRole("button", { name: "Share" }).at(-1) ?? container,
  );
  await view.findByText(
    /^Everyone in this household except guests can see the tasks/,
  );
  expect(state.sent[0]?.[2]).toMatchObject({
    object: "stube:tasks:added:" + HOUSE,
    audience: "members",
    role: "viewer",
  });
});

test("names the people of a list, and what they lose with it", async () => {
  await page.viewport(900, 740);
  const { view, container, press, dialog } = start({
    ...own,
    seen_by: "people",
    people: [ANNA, BERT],
  });
  await view.findByText("You, Anna and Bert can see the tasks in this list.");
  view.getByRole("heading", { name: "Shared with some people" });
  const drawn = (element: Element | null) =>
    element?.querySelector("use")?.getAttribute("href");
  const people = drawn(view.getByRole("button", { name: "Move house" }));
  expect(people).toMatch(/people$/);
  expect(drawn(view.getByText(/^You, Anna and Bert/).closest("p"))).toBe(
    people,
  );
  expect(drawn(view.getByRole("button", { name: "Shopping" }))).not.toBe(
    people,
  );
  await sound(container);
  await press("Recently deleted");
  (await dialog()).getByText(
    /The others see only what was deleted while they could see the list/,
  );
  await press("Close");
  await press("Edit list");
  await press("Delete list");
  (await dialog()).getByText(
    "This deletes the list with its 12 tasks. The others no longer see it. You can restore it for 30 days under Deleted lists. Then only you see it.",
  );
});

test("opens without Save when I can only see it", async () => {
  const { view, container } = start({ ...others, can_change: false });
  await view.findByText(/Anna lets you only look at it/);
  view.getByText("Boxes");
  view.getByText(/Weekly · Bert/);
  view.getByText("Keys");
  expect(view.queryByText(/in your reminders or calendar app\.$/)).toBeNull();
  for (const name of [
    /^Complete/,
    /^Edit/,
    /^Undo/,
    "Add",
    "Share",
    "Clear completed",
  ])
    expect(view.queryByRole("button", { name })).toBeNull();
  expect(view.queryByLabelText("Task")).toBeNull();
  expect(await offered(view)).not.toContain("Recently deleted");
  await view.findByRole("button", { name: "Leave list" });
  await sound(container);
});

test("changes tasks of others, and does not rename their list", async () => {
  const { view, press, dialog } = start({ ...others, people: [ANNA] });
  await view.findByText("You and Anna can see the tasks in this list.");
  view.getByText(/Anna can share it with more people/);
  view.getByRole("button", { name: "Complete Boxes" });
  view.getByText("Tick it off in your reminders or calendar app.");
  const icon = view
    .getByRole("button", { name: "Undo Van" })
    .querySelector("use");
  expect(icon?.getAttribute("href")).toMatch(/#icon-undo$/);
  expect(await offered(view)).not.toContain("Edit list");
  await press("Recently deleted");
  (await dialog()).getByText(
    /what was deleted since the list was shared with you/,
  );
});

test("clears the list after its share ends", async () => {
  const { view, state } = start(others);
  await view.findByText("Boxes");
  state.lists.pop();
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(view.queryByText("Boxes")).toBeNull();
  });
  await view.findByText("Choose a list to see its tasks.");
});

test("goes on with the other lists when one can no longer be changed", async () => {
  const { view, state, press } = start(others);
  await view.findByText("Boxes");
  state.refuse = 403;
  state.lists[2] = { ...others, can_change: false };
  await press("Complete Boxes");
  await view.findByText("You cannot do this any more, so nothing was changed.");
  await view.findByText(/lets you only look at it/);
  expect(view.queryByText(/no longer have access/)).toBeNull();
});

test("says who cannot do a weekly task, and keeps it open", async () => {
  const { view, state, press } = start({
    ...own,
    seen_by: "people",
    people: [BERT],
  });
  await press("Edit Bins");
  state.refuse = 400;
  await press("Save");
  await view.findByText(
    "This person cannot change this list. Choose someone who can.",
  );
  view.getByRole("button", { name: "Save" });
});

test("leaves a list of somebody else", async () => {
  const { view, state, press, dialog, ctx } = start(others);
  await press("Leave list");
  const asked = await dialog();
  asked.getByText(
    "You no longer see “Move house” and its tasks, also on your phones. Only Anna can share it with you again.",
  );
  state.lists.pop();
  await fireEvent.click(asked.getByRole("button", { name: "Leave list" }));
  await view.findByText("Left the list “Move house”.");
  expect(state.sent).toEqual([
    ["DELETE", "/api/v1/shares/" + SHARE, undefined],
  ]);
  expect(ctx.route.path).toBe("/shopping");
});

const { owner: _, ...left } = {
  ...others,
  can_change: false,
  can_take_over: true,
};

test("takes over a list whose owner has left", async () => {
  const { view, state, press, dialog, ctx } = start(left);
  await view.findByText(
    /You can only look at it\. Its owner has left\. You can take it over\./,
  );
  expect(await offered(view)).not.toContain("Edit list");
  await press("Take over list");
  const asked = await dialog();
  asked.getByText(
    "Its owner has left. You become its owner, so you can change its tasks, and share, rename and delete it. Nobody else gets or loses access.",
  );
  state.lists[2] = { ...own, seen_by: "people", people: [ANNA] };
  await fireEvent.click(asked.getByRole("button", { name: "Take over list" }));
  await view.findByText("The list “Move house” is yours now.");
  expect(state.sent).toEqual([
    ["POST", `/api/tasks/v1/lists/${HOUSE}/take-over`, undefined],
  ]);
  await view.findByRole("button", { name: "Share" });
  expect(view.queryByRole("button", { name: "Take over list" })).toBeNull();
  expect(ctx.route.path).toBe("/lists/" + HOUSE);
});

test("says that somebody else was faster to take over a list", async () => {
  const { view, state, press, dialog } = start(left);
  await press("Take over list");
  state.refuse = 409;
  state.lists[2] = others;
  await fireEvent.click(
    (await dialog()).getByRole("button", { name: "Take over list" }),
  );
  await view.findByText("This list has an owner now.");
  expect(view.queryByRole("button", { name: "Take over list" })).toBeNull();
});

test("says who sees a task after a move, and offers only lists to change", async () => {
  const { view, press, dialog } = start(
    { ...own, seen_by: "people", people: [ANNA] },
    "/shopping",
  );
  await press("Edit Bins");
  await press("Move to …");
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Move house" }),
  );
  // Bert cannot use that list.
  await (
    await dialog()
  ).findByText(
    "You and Anna will see it. It disappears for everyone else. It becomes your task.",
  );
  cleanup();
  const second = start({ ...others, can_change: false }, "/shopping");
  await second.press("Edit Boxes");
  await second.press("Move to …");
  await second.view.findByRole("menuitem", { name: "Private" });
  expect(
    second.view.queryByRole("menuitem", { name: "Move house" }),
  ).toBeNull();
});
