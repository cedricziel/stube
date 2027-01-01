import { fireEvent, waitFor, within } from "@testing-library/svelte";
import type { BoundFunctions, queries } from "@testing-library/dom";
import { expect } from "vitest";
import type { MountHandle } from "@stube/sdk";
import { mount } from "../src/index.ts";
import { loadTexts } from "../src/texts/index.ts";
import { Fake, milk, pantry, shopping } from "./fake.ts";

interface Mounted {
  handle: MountHandle;
  el: HTMLElement;
}

const mounted: Mounted[] = [];

type View = BoundFunctions<typeof queries>;

export async function open(fake = household(), route = "/", locale = "en") {
  const el = document.body.appendChild(document.createElement("div"));
  const ctx = fake.context(route, locale);
  const handle = await mount(el, ctx);
  mounted.push({ handle, el });
  return { ctx, container: el, view: within(el) };
}

export async function closeAll() {
  for (;;) {
    const next = mounted.pop();
    if (!next) break;
    await next.handle.unmount();
    next.el.remove();
  }
  await loadTexts("en");
}

export function household(): Fake {
  const fake = new Fake();
  fake.tables = [pantry];
  fake.rows.set(pantry.id, [milk]);
  fake.lists = [shopping];
  return fake;
}

export async function pickTable(view: View, name = "Pantry") {
  await fireEvent.click(await view.findByRole("radio", { name }));
}

export async function pickRow(view: View, name = "Milk") {
  await fireEvent.click(await view.findByRole("radio", { name }));
}

export async function chooseField(view: View, label: string, option: string) {
  await fireEvent.click(await view.findByRole("combobox", { name: label }));
  await fireEvent.click(await view.findByRole("option", { name: option }));
}

export async function fillRule(
  view: View,
  options: {
    table?: string;
    row?: string;
    stock?: string;
    minimum?: string;
    list?: string;
  } = {},
) {
  await pickTable(view, options.table ?? "Pantry");
  await pickRow(view, options.row ?? "Milk");
  await chooseField(view, "Stock field", options.stock ?? "Stock");
  await chooseField(view, "Minimum field", options.minimum ?? "Minimum");
  await fireEvent.click(
    await view.findByRole("radio", { name: options.list ?? "Shopping" }),
  );
}

export async function confirm(view: View) {
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await waitFor(() => {
    expect(view.queryByRole("heading", { name: "Workflows" })).toBeTruthy();
  });
}
