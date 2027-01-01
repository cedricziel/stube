import { createTestContext } from "@stube/sdk/testing";
import { cleanup, fireEvent, render, within } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, expect, test } from "vitest";
import { page } from "vitest/browser";
import Root from "../src/Root.svelte";
import { press as press_, offered } from "./more.ts";

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

interface List {
  id: string;
  name: string;
  kind: string;
  seen_by: string;
  owner: string | undefined;
  legacy: string | null;
  revision: number;
  deletable: boolean;
  tasks: number;
  restorable_until?: string;
}
const list = (id: string, name: string, kind: string, tasks = 0): List => ({
  id,
  name,
  kind,
  seen_by: kind === "shared" ? "household" : "you",
  owner: createTestContext().session.accountId ?? undefined,
  legacy: id === "shopping" ? id : null,
  revision: 0,
  deletable: kind === "added",
  tasks,
});
const shopping = list("shopping", "Shopping", "shared");
const mine = list("mine", "Private", "private");
const house = list("house", "Move house", "added", 5);

function open(lists: List[], route = "/shopping", answer?: () => Response) {
  const ctx = createTestContext({ route });
  const deleted: List[] = [];
  const sent: string[] = [];
  function fetch(path: string, init?: RequestInit) {
    const method = init?.method ?? "GET";
    const url = path.replace("/api/tasks/v1", "");
    const body = typeof init?.body === "string" ? init.body : "";
    if (method !== "GET") {
      sent.push((method + " " + url + " " + body).trim());
      const refused = answer?.();
      if (refused) return Promise.resolve(refused);
    }
    if (method === "POST" && url === "/lists") {
      const { name, kind } = JSON.parse(body) as List;
      const made = list(name, name, kind);
      lists.push(made);
      return Promise.resolve(Response.json(made, { status: 201 }));
    }
    if (method === "DELETE") {
      const [gone] = lists.splice(2, 1);
      if (gone)
        deleted.push({ ...gone, restorable_until: "2027-01-28T10:00:00Z" });
      return Promise.resolve(Response.json({ id: gone?.id }));
    }
    if (url.endsWith("/restore")) {
      const [back] = deleted.splice(0, 1);
      if (back) lists.push(back);
      return Promise.resolve(Response.json(back));
    }
    const items = url.includes("deleted=true")
      ? deleted
      : url.startsWith("/lists")
        ? lists
        : [];
    return Promise.resolve(Response.json({ items, next_cursor: null }));
  }
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  const view = within(document.body);
  const click = (name: string | RegExp) => press_(view, name);
  return { view, container, sent, click };
}
const sound = async (container: Element) => {
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
};

test("a new list starts with only you", async () => {
  await page.viewport(900, 740);
  const { view, container, sent, click } = open([shopping, mine]);
  await view.findByText("Your list is empty.");
  expect(view.queryByRole("button", { name: "Deleted lists" })).toBeNull();
  await click("New list");
  const only = view.getByRole<HTMLInputElement>("radio", { name: "Only you" });
  expect(only.checked).toBe(true);
  await sound(container);
  await fireEvent.input(view.getByLabelText("List name"), {
    target: { value: "Garden" },
  });
  await click("Create");
  await view.findByRole("heading", { name: "Garden" });
  await view.findByText("Only you can see and edit the tasks in this list.");
  const heading = view.getByRole("heading", { name: /^Shared with/ });
  const button = view.getByRole("button", { name: "Garden" });
  expect(button.compareDocumentPosition(heading)).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
  await view.findByText("Your list is empty.");
  // Its owner can rename and delete it, unlike Private.
  expect(await offered(view)).toContain("Edit list");
  await click("New list");
  await fireEvent.click(
    view.getByRole("radio", { name: "Everyone in your household" }),
  );
  await fireEvent.input(view.getByLabelText("List name"), {
    target: { value: "Trip" },
  });
  await click("Create");
  await view.findByText(/Everyone in this household except guests/);
  expect(sent).toEqual([
    'POST /lists {"name":"Garden","kind":"added"}',
    'POST /lists {"name":"Trip","kind":"shared"}',
  ]);
});

test("says how many tasks go and that they can come back, and restores a list", async () => {
  const { view, container, sent, click } = open(
    [shopping, mine, { ...house }],
    "/lists/house",
  );
  await view.findByText("Your list is empty.");
  await click("Edit list");
  await click("Delete list");
  let dialog = within(await view.findByRole("dialog"));
  expect(dialog.getByRole("heading").textContent).toBe("Delete “Move house”?");
  dialog.getByText(
    "This deletes the list with its 5 tasks. You can restore it for 30 days under Deleted lists.",
  );
  await sound(document.body);
  await fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(sent).toEqual([]);
  await click("Delete list");
  dialog = within(await view.findByRole("dialog"));
  await fireEvent.click(dialog.getByRole("button", { name: "Delete list" }));
  await view.findByText(/^Deleted the list “Move house”\. You can restore it/);
  await sound(container);

  await click("Deleted lists");
  dialog = within(await view.findByRole("dialog"));
  dialog.getByText(/^5 tasks, until .*2027/);
  await sound(document.body);
  await fireEvent.click(
    dialog.getByRole("button", { name: "Restore Move house" }),
  );
  await view.findByText("Restored the list “Move house”.");
  await view.findByRole("heading", { name: "Move house" });
  expect(view.queryByRole("button", { name: "Deleted lists" })).toBeNull();
  expect(sent).toEqual([
    "DELETE /lists/house?revision=0",
    "POST /lists/house/restore",
  ]);
});

test("says why a list was not made", async () => {
  const detail = "Private and Household say who sees a list. Choose another.";
  const answers = [
    Response.json(
      {
        type: "urn:stube:problem:validation",
        title: "No",
        status: 400,
        errors: [{ pointer: "/name", detail }],
      },
      { status: 400, headers: { "content-type": "application/problem+json" } },
    ),
    Response.json(
      {
        type: "urn:stube:problem:insufficient-storage",
        title: "No",
        status: 507,
      },
      { status: 507, headers: { "content-type": "application/problem+json" } },
    ),
  ];
  const { view, click } = open([shopping, mine], "/shopping", () => {
    const next = answers.shift();
    if (!next) throw new Error("One request too many");
    return next;
  });
  await view.findByText("Your list is empty.");
  await click("New list");
  const field = view.getByLabelText<HTMLInputElement>("List name");
  await fireEvent.input(field, { target: { value: "Household" } });
  await click("Create");
  await view.findByText(detail);
  expect(field.value).toBe("Household");
  await fireEvent.input(field, { target: { value: "Garden" } });
  await click("Create");
  await view.findByText(/^You have 20 lists of your own/);
  expect(view.queryByRole("button", { name: "Retry" })).toBeNull();
});
