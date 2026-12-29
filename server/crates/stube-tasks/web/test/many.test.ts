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
import { lists } from "./fixtures";

afterEach(cleanup);

function open() {
  const ctx = createTestContext({ route: "/shopping" });
  const items: object[] = [];
  const sent: { path: string; body: unknown }[] = [];
  function fetch(path: string, init?: RequestInit) {
    if (typeof init?.body === "string") {
      const body = JSON.parse(init.body) as {
        label?: string;
        labels?: string[];
      };
      sent.push({ path, body });
      const added = (body.labels ?? [body.label]).map((label) => ({
        id: crypto.randomUUID(),
        label,
        checked: false,
        revision: 0,
      }));
      items.push(...added);
      return Promise.resolve(
        Response.json(body.labels ? { items: added } : added[0], {
          status: 201,
        }),
      );
    }
    if (path.endsWith("/lists")) return Promise.resolve(lists());
    const found = path.includes("/shopping?") ? items : [];
    return Promise.resolve(Response.json({ items: found, next_cursor: null }));
  }
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  const view = within(container);
  const field = async () => {
    const input = await view.findByRole<HTMLInputElement>("textbox", {
      name: "Task",
    });
    await waitFor(() => {
      expect(input.disabled).toBe(false);
    });
    return input;
  };
  /** Pastes, and tells whether the browser still puts the text in the field. */
  async function paste(text: string) {
    const input = await field();
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    return input.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData,
        bubbles: true,
        cancelable: true,
      }),
    );
  }
  return { view, container, sent, field, paste };
}

test("adds each pasted line", async () => {
  const { view, container, sent, paste, field } = open();
  await fireEvent.input(await field(), { target: { value: "Butter" } });
  expect(await paste("Milk\r\nBread\nTwo eggs")).toBe(false);
  const lines = await view.findByRole<HTMLTextAreaElement>("textbox", {
    name: "Tasks, one on each line",
  });
  expect(lines.value).toBe("Butter\nMilk\nBread\nTwo eggs");
  await waitFor(() => {
    expect(document.activeElement).toBe(lines);
  });
  expect(view.queryByRole("checkbox", { name: "Repeat weekly" })).toBeNull();
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
  await fireEvent.click(view.getByRole("button", { name: "Add 4 tasks" }));
  await view.findByText("Two eggs");
  expect(sent).toEqual([
    {
      path: "/api/tasks/v1/shopping/batch",
      body: {
        labels: ["Butter", "Milk", "Bread", "Two eggs"],
        list_id: "shopping",
      },
    },
  ]);
  const input = await field();
  await waitFor(() => {
    expect(document.activeElement).toBe(input);
  });
});

test("leaves out marks and empty lines", async () => {
  const { view, sent, paste } = open();
  await paste(
    "- Milk\n\n* Bread\n•\tEggs\n[ ] Salt\n- [x] Tea - green\n   \n-\n2 lemons",
  );
  await fireEvent.click(
    await view.findByRole("button", { name: "Add 6 tasks" }),
  );
  await view.findByText("Eggs");
  expect(sent[0]?.body).toMatchObject({
    labels: ["Milk", "Bread", "Eggs", "Salt", "Tea - green", "2 lemons"],
  });
});

test("leaves one pasted line to the field", async () => {
  const { view, paste } = open();
  expect(await paste("Milk\n")).toBe(true);
  expect(view.queryByRole("button", { name: /^Add \d/ })).toBeNull();
});

test("keeps the field ready after Enter", async () => {
  const { view, field } = open();
  const input = await field();
  await fireEvent.input(input, { target: { value: "Milk" } });
  const form = input.closest("form");
  if (!form) throw new Error("no form");
  await fireEvent.submit(form);
  await view.findByText("Milk");
  await waitFor(() => {
    expect(document.activeElement).toBe(input);
  });
  expect(input.value).toBe("");
});

test("names the line that is too long", async () => {
  const { view, sent, paste } = open();
  await paste("Milk\n" + "x".repeat(201) + "\nBread");
  expect(
    await view.findByText(/^Task 2 has more than 200 characters: “x{40}…”$/),
  ).toBeTruthy();
  const add = view.getByRole<HTMLButtonElement>("button", {
    name: "Add 3 tasks",
  });
  expect(add.disabled).toBe(true);
  const lines = view.getByRole("textbox", { name: "Tasks, one on each line" });
  await fireEvent.input(lines, {
    target: { value: Array(101).fill("Milk").join("\n") },
  });
  expect(
    await view.findByText("Add at most 100 tasks at once. These are 101."),
  ).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  expect(await view.findByRole("textbox", { name: "Task" })).toBeTruthy();
  expect(sent).toEqual([]);
});
