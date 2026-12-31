import { createTestContext } from "@stube/sdk/testing";
import { render, fireEvent, cleanup } from "@testing-library/svelte";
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

test("named lists mix tasks and survive rename", async () => {
  const ctx = createTestContext();
  const lists: {
    name: string;
    id: string;
    legacy: string | null;
    revision: number;
  }[] = [{ id: "one", name: "Shopping", legacy: "shopping", revision: 1 }];
  const tasks: unknown[] = [];
  const weekly: unknown[] = [];
  const sam = {
    id: "sam",
    display_name: "Sam",
    username: "sam",
    role: "member",
  };
  function respond(path: string, init?: RequestInit) {
    const body =
      typeof init?.body === "string"
        ? (JSON.parse(init.body) as { name: string })
        : { name: "" };
    if (path.endsWith("/lists") && init?.method === "POST") {
      const list = { ...body, id: "two", legacy: null, revision: 1 };
      lists.push(list);
      return Response.json(list);
    }
    if (path.endsWith("/lists/two") && init?.method === "PUT") {
      expect(body).toEqual({ name: "Summer", revision: 1 });
      const list = lists[1];
      if (!list) throw new Error("Missing list");
      return Response.json(
        Object.assign(list, { name: body.name, revision: 2 }),
      );
    }
    if (path.endsWith("/shopping") && init?.method === "POST") {
      expect(body).toEqual({ label: "Pack", list_id: "two" });
      tasks.push({ ...body, id: "a", revision: 1, checked: false });
      return Response.json(tasks[0]);
    }
    if (path.endsWith("/chores") && init?.method === "POST") {
      expect(body).toEqual({
        title: "Water plants",
        due_on: "2026-12-29",
        assignee: sam.id,
        list_id: "two",
      });
      weekly.push({ ...body, id: "b" });
      return Response.json(weekly[0]);
    }
    const items = path.endsWith("/lists")
      ? lists
      : path.endsWith("/members")
        ? [sam]
        : path.includes("shopping?list_id=two&")
          ? tasks
          : path.includes("chores?list_id=two&")
            ? weekly
            : [];
    return Response.json({ items, next_cursor: null });
  }
  const view = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string, init?: RequestInit) =>
          Promise.resolve(respond(path, init)),
      },
    },
  });
  const click = (name: string | RegExp) => press_(view, name);
  const fill = async (label: string, value: string) =>
    fireEvent.input(await view.findByLabelText(label), { target: { value } });
  await view.findByText("Your list is empty.");
  await click("New list");
  await fill("List name", "Trip");
  await fireEvent.click(view.getByLabelText("Everyone in your household"));
  await click("Create");
  await view.findByRole("heading", { name: "Trip" });
  await view.findByText("Your list is empty.");
  await fill("Task", "Pack");
  await click("Add");
  await view.findByText("Pack");
  await fill("Task", "Water plants");
  await fireEvent.click(view.getByLabelText("Repeat weekly"));
  await fill("Due date", "2026-12-29");
  await fireEvent.click(view.getByRole("combobox", { name: "Assigned to" }));
  await fireEvent.click(view.getByRole("option", { name: "Sam" }));
  await click("Add");
  await view.findByText(meta("Weekly · Sam · Dec 29"));
  await click("Edit list");
  await fill("List name", "Summer");
  await click("Save");
  await view.findByRole("heading", { name: "Summer" });
  expect(view.getByText("Water plants")).toBeTruthy();
  expect(view.getByText("Pack")).toBeTruthy();
  const selectList = async (name: string) => {
    await fireEvent.click(view.getByRole("combobox", { name: "Lists" }));
    await fireEvent.click(view.getByRole("option", { name }));
  };
  await selectList("Shopping");
  await view.findByText("Your list is empty.");
  expect(view.queryByText("Pack")).toBeNull();
  expect(view.queryByText("Water plants")).toBeNull();
  await selectList("Summer");
  await view.findByText("Pack");
  expect(view.getByText("Water plants")).toBeTruthy();
});

test("the same list keeps its draft across aliases and rejected writes", async () => {
  const ctx = createTestContext({ route: "/shopping" });
  const view = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string, init?: RequestInit) =>
          Promise.resolve(
            init?.method === "POST"
              ? new Response(null, { status: 422 })
              : Response.json({
                  items: path.endsWith("/lists")
                    ? [
                        {
                          id: "one",
                          legacy: "shopping",
                          name: "Market",
                          revision: 2,
                        },
                      ]
                    : [],
                  next_cursor: null,
                }),
          ),
      },
    },
  });
  await view.findByText("Your list is empty.");
  await fireEvent.input(view.getByLabelText("Task"), {
    target: { value: "Milk" },
  });
  ctx.navigate("/lists/stube:tasks:list:one");
  await view.findByDisplayValue("Milk");
  await fireEvent.click(view.getByText("Add"));
  await view.findByText("Check the details and try again.");
  expect(view.getByDisplayValue("Milk").hasAttribute("disabled")).toBe(false);
  expect(view.getByText("New list").hasAttribute("disabled")).toBe(false);
});

test("list names count Unicode characters after trimming", async () => {
  const ctx = createTestContext();
  const view = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string) =>
          Promise.resolve(
            Response.json({
              items: path.endsWith("/lists")
                ? [
                    {
                      id: "one",
                      legacy: "shopping",
                      name: "Market",
                      revision: 2,
                    },
                  ]
                : [],
              next_cursor: null,
            }),
          ),
      },
    },
  });
  await view.findByText("Your list is empty.");
  await fireEvent.click(view.getByText("New list"));
  const field = view.getByLabelText("List name");
  const name = "🌱".repeat(80);
  await fireEvent.input(field, { target: { value: name + "x" } });
  expect(view.getByText("Create").hasAttribute("disabled")).toBe(true);
  await fireEvent.input(field, { target: { value: " " + name + " " } });
  expect(view.getByText("Create").hasAttribute("disabled")).toBe(false);
  expect(field.hasAttribute("maxlength")).toBe(false);
});
