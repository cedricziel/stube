import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";

import Root from "../src/Root.svelte";
import { loadTexts } from "../src/texts/index.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2027-03-17T10:00:00"));
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await loadTexts("en");
  await page.viewport(360, 740);
});

const list = (legacy: string, name: string) => ({
  id: legacy,
  legacy,
  name,
  revision: 1,
});

function open(route: string, locale: string, items: object[], name?: string) {
  const writes: string[] = [];
  const fetch = (path: string, init?: RequestInit) => {
    if ((init?.method ?? "GET") !== "GET") writes.push(path);
    return Promise.resolve(
      Response.json({
        items: path.endsWith("/lists")
          ? [
              list("shopping", name ?? "Shopping"),
              list("chores", "Chores"),
            ]
          : path.includes("/chores?") && route === "/chores"
            ? items
            : [],
        next_cursor: null,
      }),
    );
  };
  const ctx = createTestContext({ session: { locale }, route });
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  return { ctx, container, view: within(container), writes };
}

const chore = (id: string, due_on: string) => ({
  id,
  title: id,
  due_on,
  assignee: null,
  revision: 1,
});

test("says in words and colour which tasks are due", async () => {
  const { container, view } = open("/chores", "en-GB", [
    chore("late", "2027-03-10"),
    chore("now", "2027-03-17"),
    chore("next", "2027-03-18"),
    chore("soon", "2027-04-02"),
    chore("far", "2028-02-01"),
  ]);
  await view.findByText("late");
  const due = [...container.querySelectorAll("li small")].map((meta) =>
    meta.textContent.replace(/\s+/g, " ").trim(),
  );
  expect(due).toEqual([
    "Weekly · Unassigned · Overdue · 10 Mar",
    "Weekly · Unassigned · Today",
    "Weekly · Unassigned · Tomorrow",
    "Weekly · Unassigned · 2 Apr",
    "Weekly · Unassigned · 1 Feb 2028",
  ]);
  const colour = (text: string) =>
    getComputedStyle(view.getByText(text, { exact: false, selector: "em" }))
      .color;
  expect(colour("Overdue")).not.toBe(colour("Tomorrow"));
  expect(colour("Today")).not.toBe(colour("Tomorrow"));
});

test("shows untouched first lists in German and leaves renamed ones", async () => {
  await loadTexts("de");
  await page.viewport(1100, 800);
  const { view } = open("/shopping", "de", []);
  await view.findByRole("heading", { level: 2, name: "Einkaufen" });
  view.getByRole("button", { name: "Hausarbeit" });
  cleanup();
  const renamed = open("/shopping", "de", [], "Markt");
  await renamed.view.findByRole("heading", { level: 2, name: "Markt" });
});

test("edits a first list under its German name and renames nothing by itself", async () => {
  await loadTexts("de");
  await page.viewport(1100, 800);
  const { view, writes } = open("/shopping", "de", []);
  await view.findByRole("heading", { level: 2, name: "Einkaufen" });
  await fireEvent.click(view.getByRole("button", { name: "Weitere Aktionen" }));
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Liste bearbeiten" }),
  );
  const name = await view.findByRole<HTMLInputElement>("textbox", {
    name: "Name der Liste",
  });
  expect(name.value).toBe("Einkaufen");
  const save = view.getByRole<HTMLButtonElement>("button", {
    name: "Speichern",
  });
  await waitFor(() => {
    expect(save.disabled).toBe(false);
  });
  await fireEvent.click(save);
  await waitFor(() => {
    expect(view.queryByRole("textbox", { name: "Name der Liste" })).toBeNull();
  });
  expect(writes).toEqual([]);
});

test("keeps the list's actions in one menu and the bottom quiet", async () => {
  const { container, view } = open("/shopping", "en-GB", []);
  await view.findByRole("heading", { name: "Your list is empty." });
  const more = view.getByRole("button", { name: "More actions" });
  for (const name of ["Edit list", "Refresh", "Connect a phone"])
    expect(view.queryByRole("button", { name })).toBeNull();
  more.focus();
  await fireEvent.keyDown(more, { key: "ArrowDown" });
  await waitFor(() => {
    expect(
      view.getAllByRole("menuitem").map((item) => item.textContent.trim()),
    ).toEqual(["Edit list", "Refresh", "Recently deleted", "Connect a phone"]);
  });
  await fireEvent.click(view.getByRole("menuitem", { name: "Edit list" }));
  const name = await view.findByRole("textbox", { name: "List name" });
  await waitFor(() => {
    expect(document.activeElement).toBe(name);
  });
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(document.activeElement).toBe(
      container.querySelector("[data-more] button"),
    );
  });
});
