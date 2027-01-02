import { createTestContext } from "@stube/sdk/testing";
import { render, fireEvent, cleanup, waitFor } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, test, expect, beforeEach, vi } from "vitest";
import Root from "../src/Root.svelte";
import { press as press_, meta } from "./more.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-20T10:00:00"));
});
afterEach(() => {
  vi.useRealTimers();
});

afterEach(cleanup);
const sam = { id: "sam", display_name: "Sam", username: "sam", role: "member" };
const alex = { ...sam, id: "alex", display_name: "Alex", username: "alex" };

/** A household with one item, one chore and an empty list, as the server keeps it. */
function household() {
  const members = [sam, alex];
  const items = [{ id: "milk", label: "Mlik", checked: false, revision: 1 }];
  const chores = [
    {
      id: "bins",
      title: "Bins",
      due_on: "2027-01-05",
      assignee: "sam",
      revision: 1,
    },
  ];
  const lists = [
    { id: "s", name: "Shopping", legacy: "shopping", revision: 1 },
    { id: "trip", name: "Trip", legacy: null, revision: 1 },
  ].map((list) => ({ ...list, deletable: !list.legacy }));
  const deleted = new Map<string, (() => void)[]>();
  const replies = new Map<string, { status: number; body: unknown }>();
  const writes: { method: string; path: string; body: unknown }[] = [];
  const server = {
    members,
    items,
    chores,
    lists,
    writes,
    lose: false,
    status: 0,
    problem: "",
    deletion,
    fetch,
  };
  function deletion(restore: (() => void)[]) {
    const deletion_id = "d" + String(deleted.size);
    deleted.set(deletion_id, restore);
    return { deletion_id, count: restore.length };
  }
  function remove<T>(rows: T[], keep: (row: T) => boolean) {
    const restore = rows.flatMap((row, i) =>
      keep(row) ? [] : [() => void rows.splice(i, 0, row)],
    );
    rows.splice(0, rows.length, ...rows.filter(keep));
    return restore;
  }
  function write(path: string, method: string, body: Record<string, unknown>) {
    const [, kind = "", id = "", action] = path.split("/");
    const rows: { id: string; revision: number }[] =
      kind === "lists" ? lists : kind === "chores" ? chores : items;
    if (kind === "deletions") {
      const restore = deleted.get(id) ?? [];
      deleted.set(id, []);
      for (const back of restore) back();
      return { restored: restore.length };
    }
    if (id === "clear-completed")
      return deletion(remove(items, (row) => !row.checked));
    const row = rows.find((row) => row.id === id);
    if (!row) return new Response(null, { status: 404 });
    if (method === "DELETE") {
      const gone = remove(rows, (other) => other !== row);
      return kind === "lists" ? { id } : deletion(gone);
    }
    if (action === "checked") Object.assign(row, { checked: body["checked"] });
    else Object.assign(row, body);
    row.revision++;
    return row;
  }
  function fetch(url: string, init?: RequestInit): Response {
    if (url === "/api/v1/household/members")
      return Response.json({ items: members });
    const [path = ""] = url.slice("/api/tasks/v1".length).split("?");
    const method = init?.method ?? "GET";
    if (method === "GET") {
      const rows =
        path === "/lists"
          ? lists
          : !url.includes("list_id=s")
            ? []
            : path === "/chores"
              ? chores
              : items;
      return Response.json({ items: rows, next_cursor: null });
    }
    if (server.status) {
      const { status, problem: type } = server;
      server.status = 0;
      const headers = { "Content-Type": "application/problem+json" };
      return Response.json({ type }, { status, headers });
    }
    const key = new Headers(init?.headers).get("Idempotency-Key") ?? "";
    let reply = replies.get(key);
    if (!reply) {
      const body = JSON.parse(
        typeof init?.body === "string" ? init.body : "{}",
      ) as Record<string, unknown>;
      writes.push({ method, path: url.slice("/api/tasks/v1".length), body });
      const result = write(path, method, body);
      reply =
        result instanceof Response
          ? { status: result.status, body: {} }
          : { status: 200, body: structuredClone(result) };
      replies.set(key, reply);
    }
    if (server.lose) {
      server.lose = false;
      throw new Error("lost");
    }
    return Response.json(reply.body, { status: reply.status });
  }
  return server;
}

function open(server: ReturnType<typeof household>) {
  const ctx = createTestContext({ route: "/shopping" });
  const view = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string, init?: RequestInit) =>
          Promise.resolve().then(() => server.fetch(path, init)),
      },
    },
  });
  const value = (label: string) => {
    const input = view.getByLabelText(label);
    return input instanceof HTMLInputElement ? input.value : undefined;
  };
  const reread = () => fireEvent(document, new Event("visibilitychange"));
  const focused = (name: string) =>
    waitFor(() => {
      expect(document.activeElement).toBe(view.getByRole("button", { name }));
    });
  const click = (name: string) => press_(view, name);
  const fill = async (label: string, value: string) =>
    fireEvent.input(await view.findByLabelText(label), { target: { value } });
  return { ...view, click, fill, value, reread, focused };
}

const accessible = async (container: Element) => {
  const results = await axe.run(container, {
    rules: { region: { enabled: false } },
  });
  expect(results.violations.map((v) => v.id)).toEqual([]);
};

test("correct a task", async () => {
  const server = household();
  const view = open(server);
  await view.click("Edit Mlik");
  await view.fill("Name", "Milk");
  await accessible(view.container);
  server.lose = true;
  await view.click("Save");
  await view.click("Retry");
  await view.findByText("Milk");
  expect(server.writes).toEqual([
    {
      method: "PUT",
      path: "/shopping/milk",
      body: { label: "Milk", revision: 1 },
    },
  ]);

  await view.click("Edit Bins");
  await view.fill("Name", "Recycling");
  await view.fill("Due date", "2026-12-29");
  await fireEvent.click(view.getByRole("combobox", { name: "Assigned to" }));
  await fireEvent.click(view.getByRole("option", { name: "Alex" }));
  await view.click("Save");
  await view.findByText(meta("Weekly · Alex · Dec 29"));
  expect(server.writes[1]?.body).toEqual({
    title: "Recycling",
    due_on: "2026-12-29",
    assignee: "alex",
    revision: 1,
  });

  // Someone else changes the item while it is being edited: the typing stays.
  await view.click("Edit Milk");
  await view.fill("Name", "Cream");
  Object.assign(server.items[0] ?? {}, { label: "Oat milk", revision: 9 });
  server.status = 409;
  await view.click("Save");
  await view.findByText(
    "Someone else changed this task. It is now “Oat milk”.",
  );
  expect(view.value("Name")).toBe("Cream");
  expect(view.queryByRole("button", { name: "Retry" })).toBeNull();
  await view.click("Save");
  await view.findByRole("button", { name: "Edit Cream" });
  expect(server.writes.at(-1)?.body).toEqual({ label: "Cream", revision: 9 });

  // Deleted by someone else: say so, and keep the list.
  await view.click("Edit Cream");
  server.items.splice(0);
  await view.click("Save");
  await view.findByText("That task was already removed.");
  expect(view.queryByText(/no longer have access/)).toBeNull();
  await view.click("Edit Recycling");
  server.status = 403;
  await view.click("Save");
  await view.findByText(/no longer have access/);
  expect(view.queryByText("Recycling")).toBeNull();
});

test("delete and undo", async () => {
  const server = household();
  const view = open(server);
  await view.click("Edit Mlik");
  server.lose = true;
  await view.click("Delete");
  await view.click("Retry");
  await view.findByText("Deleted “Mlik”.");
  expect(view.queryByRole("button", { name: "Edit Mlik" })).toBeNull();
  await accessible(view.container);
  await view.click("Undo delete");
  await view.findByRole("button", { name: "Edit Mlik" });
  expect(view.queryByText("Deleted “Mlik”.")).toBeNull();
  expect(server.writes.map((w) => w.method + " " + w.path)).toEqual([
    "DELETE /shopping/milk?revision=1",
    "POST /deletions/d0/restore",
  ]);

  await view.click("Edit Bins");
  await view.click("Delete");
  await view.findByText("Deleted “Bins”.");
  server.status = 404;
  await view.click("Undo delete");
  await view.findByText("Undo is no longer possible.");
  expect(view.queryByRole("button", { name: "Undo delete" })).toBeNull();

  // A task removed elsewhere closes its editor and leaves the list usable.
  await view.click("Edit Mlik");
  const [milk] = server.items.splice(0);
  await fireEvent(document, new Event("visibilitychange"));
  await view.findByText("That task was already removed.");
  expect(view.queryByLabelText("Name")).toBeNull();

  server.items.push(milk ?? { id: "", label: "", checked: false, revision: 0 });
  await view.click("Refresh");
  await view.findByRole("checkbox", { name: "Complete Mlik" });
  server.items.splice(0);
  await view.click("Complete Mlik");
  await view.findByText("“Mlik”: That task was already removed.");
  expect(view.queryByText(/no longer have access/)).toBeNull();
});

test("a task that is back is not said to be removed", async () => {
  const removed = "That task was already removed.";
  const server = household();
  const view = open(server);
  for (const edits of [true, false]) {
    if (edits) await view.click("Edit Mlik");
    else await view.findByRole("checkbox", { name: "Complete Mlik" });
    const milk = server.items.splice(0);
    if (edits) await view.reread();
    else await view.click("Complete Mlik");
    const told = edits ? removed : `“Mlik”: ${removed}`;
    await view.findByText(told);
    await view.click("Refresh");
    await view.findByText(told);
    server.items.push(...milk);
    await view.click("Refresh");
    await view.findByRole("checkbox", { name: "Complete Mlik" });
    await waitFor(() => {
      expect(view.queryByText(told)).toBeNull();
    });
  }
});

test("clear completed", async () => {
  const server = household();
  server.items.push({ id: "eggs", label: "Eggs", checked: true, revision: 1 });
  const view = open(server);
  await view.click("Clear completed");
  await view.findByText("Cleared 1 completed task.");
  expect(view.queryByText("Eggs")).toBeNull();
  expect(server.writes[0]).toEqual({
    method: "POST",
    path: "/shopping/clear-completed",
    body: { list_id: "s" },
  });
  await view.click("Undo clear");
  await view.findByText("Completed (1)");
  expect(view.getByText("Eggs")).toBeTruthy();
});

test("delete a list", async () => {
  const server = household();
  const view = open(server);
  await view.click("Edit list");
  expect(view.queryByRole("button", { name: "Delete list" })).toBeNull();
  await view.click("Cancel");
  await fireEvent.click(view.getByRole("combobox", { name: "Lists" }));
  await fireEvent.click(view.getByRole("option", { name: "Trip" }));
  await view.click("Edit list");
  server.status = 409;
  server.problem = "urn:stube:problem:tasks:list-not-empty";
  await view.click("Delete list");
  await view.findByText(/still has tasks/);
  await view.click("Edit list");
  server.lose = true;
  await view.click("Delete list");
  await view.click("Retry");
  await view.findByText("Deleted the list “Trip”.");
  await view.findByRole("heading", { name: "Shopping" });
  await fireEvent.click(view.getByRole("combobox", { name: "Lists" }));
  expect(view.queryByRole("option", { name: "Trip" })).toBeNull();
});

test("a renamed list keeps the typed name", async () => {
  const server = household();
  const view = open(server);
  await view.click("Edit list");
  await view.fill("List name", "Groceries");
  Object.assign(server.lists[0] ?? {}, { name: "Food", revision: 4 });
  server.status = 409;
  await view.click("Save");
  await view.findByText("Someone else changed this list. It is now “Food”.");
  expect(view.value("List name")).toBe("Groceries");
  await waitFor(() => {
    expect(document.activeElement).toBe(view.getByLabelText("List name"));
  });
  await view.click("Save");
  await view.findByRole("heading", { name: "Groceries" });
  expect(server.writes.at(-1)?.body).toEqual({
    name: "Groceries",
    revision: 4,
  });
});

test("cleared counts come from the server", async () => {
  const server = household();
  server.items.push({ id: "eggs", label: "Eggs", checked: true, revision: 1 });
  const view = open(server);
  await view.findByText("Completed (1)");
  server.items.push({ id: "jam", label: "Jam", checked: true, revision: 1 });
  await view.click("Clear completed");
  await view.findByText("Cleared 2 completed tasks.");
  await view.click("Undo clear");
  await view.findByText("Completed (2)");
  // Someone else cleared or reopened them first.
  for (const item of server.items) item.checked = false;
  await view.click("Clear completed");
  await view.findByText("There was nothing left to clear.");
  expect(view.queryByRole("button", { name: "Undo clear" })).toBeNull();
});

test("focus follows a save and a delete", async () => {
  const view = open(household());
  await view.click("Edit Mlik");
  await view.fill("Name", "Milk");
  await view.click("Save");
  await view.focused("Edit Milk");
  await view.click("Edit Milk");
  await view.click("Delete");
  await view.focused("Undo delete");
});

test("typing survives another member completing the task", async () => {
  const server = household();
  const view = open(server);
  await view.click("Edit Mlik");
  await view.fill("Name", "Milk");
  Object.assign(server.items[0] ?? {}, { checked: true, revision: 2 });
  server.items.push({ id: "jam", label: "Jam", checked: false, revision: 1 });
  await view.reread();
  await view.findByRole("checkbox", { name: "Complete Jam" });
  expect(view.value("Name")).toBe("Milk");
});

test("an assignee who left must be replaced before saving", async () => {
  const server = household();
  const view = open(server);
  const save = () => view.getByRole("button", { name: "Save" });
  await view.click("Edit Bins");
  await view.fill("Name", "Recycling");
  // Another member changes the chore, and its assignee leaves meanwhile.
  Object.assign(server.chores[0] ?? {}, { due_on: "2027-01-12", revision: 9 });
  server.members.shift();
  server.status = 409;
  await view.click("Save");
  await view.findByText(/^Someone else changed this task/);
  await waitFor(() => {
    expect(view.getByLabelText("Name").hasAttribute("disabled")).toBe(false);
  });
  expect(view.value("Name")).toBe("Recycling");
  expect(save().hasAttribute("disabled")).toBe(true);
  await fireEvent.click(view.getByRole("combobox", { name: "Assigned to" }));
  await fireEvent.click(view.getByRole("option", { name: "Alex" }));
  await view.click("Save");
  await view.findByRole("button", { name: "Edit Recycling" });
  expect(server.writes.at(-1)?.body).toMatchObject({
    assignee: "alex",
    revision: 9,
  });
});
test("a lost delete reply tells one story", async () => {
  const server = household();
  const view = open(server);
  await view.click("Edit Mlik");
  server.lose = true;
  await view.click("Delete");
  await view.findByRole("button", { name: "Retry" });
  await view.reread();
  await waitFor(() => {
    expect(view.queryByLabelText("Name")).toBeNull();
  });
  await view.click("Retry");
  await view.findByText("Deleted “Mlik”.");
  // The status says "Refreshing…" until the read ends.
  await waitFor(() => {
    expect(view.queryByText("Refreshing…")).toBeNull();
  });
  expect(view.queryByText("That task was already removed.")).toBeNull();
});
