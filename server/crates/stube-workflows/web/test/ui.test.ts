import { waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { rule, ruleId } from "./fake.ts";
import { closeAll, household, open } from "./household.ts";

afterEach(closeAll);

test("web_list_keyboard_and_axe", async () => {
  const fake = household();
  fake.rules = [rule()];
  const { container, view } = await open(fake, "/");
  const heading = await view.findByRole("heading", { name: "Workflows" });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  expect(await axeViolations(container)).toEqual([]);

  const turnOn = view.getByRole("button", { name: "Turn on" });
  turnOn.focus();
  await userEvent.keyboard("{Enter}");
  const dialog = await view.findByRole("dialog", { name: "Turn on rule" });
  await waitFor(() => {
    expect(dialog.contains(document.activeElement)).toBe(true);
  });
  expect(await axeViolations(container)).toEqual([]);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(turnOn);
  });
});

test("web_list_german_and_formal", async () => {
  const fake = household();
  fake.rules = [rule()];
  const { view } = await open(fake, "/", "de");
  expect(await view.findByRole("heading", { name: "Abläufe" })).toBeTruthy();
  await view.findByRole("button", { name: "Einschalten" });
  expect(sayingDu(de)).not.toBeNull();
  await closeAll();

  const formal = household();
  formal.rules = [
    {
      id: `stube:workflows:rule:${ruleId}`,
      revision: 2,
      enabled: false,
      available: false,
    },
  ];
  const { view: formalView } = await open(formal, "/", "de-x-formal");
  expect(
    await formalView.findByRole("heading", { name: "Abläufe" }),
  ).toBeTruthy();
  expect(
    await formalView.findByText(
      "Sie können die Tabelle oder Liste dieser Regel nicht mehr sehen.",
    ),
  ).toBeTruthy();
  expect(sayingDu(deFormal)).toBeNull();
});
