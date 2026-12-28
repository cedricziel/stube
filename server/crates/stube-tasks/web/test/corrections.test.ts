import { createTestContext } from "@stube/sdk/testing";
import { render, fireEvent, cleanup, waitFor } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, test, expect } from "vitest";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const sam = { id: "sam", display_name: "Sam", username: "sam", role: "member" };
const alex = { ...sam, id: "alex", display_name: "Alex", username: "alex" };

/** A household with one item and one chore, as the server keeps it. */
function household() {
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
  const replies = new Map<string, { status: number; body: unknown }>();
  const writes: { method: string; path: string; body: unknown }[] = [];
  const server = {
    items,
    chores,
    lists,
    writes,
    lose: false,
    status: 0,
    problem: "",
    fetch,
  };
  function write(path: string, body: Record<string, unknown>) {
    const [, kind = "", id = "", action] = path.split("/");
    const rows: { id: string; revision: number }[] =
      kind === "lists" ? lists : kind === "chores" ? chores : items;
    const row = rows.find((row) => row.id === id);
    if (!row) return new Response(null, { status: 404 });
    if (action === "checked") Object.assign(row, { checked: body["checked"] });
    else Object.assign(row, body);
    row.revision++;
    return row;
  }
  function fetch(url: string, init?: RequestInit): Response {
    if (url === "/api/v1/household/members")
      return Response.json({ items: [sam, alex] });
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
      return Response.json({ type }, { status });
    }
    const key = new Headers(init?.headers).get("Idempotency-Key") ?? "";
    let reply = replies.get(key);
    if (!reply) {
      const body = JSON.parse(
        typeof init?.body === "string" ? init.body : "{}",
      ) as Record<string, unknown>;
      writes.push({ method, path: url.slice("/api/tasks/v1".length), body });
      const result = write(path, body);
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
  const click = async (name: string) => {
    const button = await view.findByRole("button", { name });
    await waitFor(() => {
      expect(button.hasAttribute("disabled")).toBe(false);
    });
    await fireEvent.click(button);
  };
  const fill = async (label: string, value: string) =>
    fireEvent.input(await view.findByLabelText(label), { target: { value } });
  return { ...view, click, fill };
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
  await view.findByText("Weekly · Alex · 2026-12-29");
  expect(server.writes[1]?.body).toEqual({
    title: "Recycling",
    due_on: "2026-12-29",
    assignee: "alex",
    revision: 1,
  });

  // Someone else changes the item while it is being edited.
  await view.click("Edit Milk");
  await view.fill("Name", "Cream");
  Object.assign(server.items[0] ?? {}, { label: "Oat milk", revision: 9 });
  server.status = 409;
  await view.click("Save");
  await view.findByText(/This list changed/);
  await view.findByText("Oat milk");
  expect(view.queryByLabelText("Name")).toBeNull();

  // Deleted by someone else: say so, and keep the list.
  await view.click("Edit Oat milk");
  server.items.splice(0);
  await view.click("Save");
  await view.findByText("That task was already removed.");
  expect(view.queryByText(/no longer have access/)).toBeNull();
  server.items.push({ id: "bread", label: "Bread", checked: false, revision: 1 });
  await view.click("Refresh");

  // A task removed elsewhere closes its editor and leaves the list usable.
  await view.click("Edit Bread");
  const [bread] = server.items.splice(0);
  await fireEvent(document, new Event("visibilitychange"));
  await view.findByText("That task was already removed.");
  expect(view.queryByLabelText("Name")).toBeNull();

  server.items.push(bread ?? { id: "", label: "", checked: false, revision: 0 });
  await view.click("Refresh");
  await view.findByRole("button", { name: "Complete Bread" });
  server.items.splice(0);
  await view.click("Complete Bread");
  await view.findByText("That task was already removed.");
  expect(view.queryByText(/no longer have access/)).toBeNull();

  await view.click("Edit Recycling");
  server.status = 403;
  await view.click("Save");
  await view.findByText(/no longer have access/);
  expect(view.queryByText("Recycling")).toBeNull();
});
