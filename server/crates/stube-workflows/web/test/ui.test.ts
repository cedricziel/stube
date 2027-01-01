import { fireEvent, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { definition, rule, ruleId, secondRuleId } from "./fake.ts";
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

test("web_actions_german_and_formal", async () => {
  const german = household();
  german.rules = [rule({ enabled: true })];
  const { view } = await open(german, "/", "de");
  expect(await view.findByRole("heading", { name: "Abläufe" })).toBeTruthy();
  await fireEvent.click(
    await view.findByRole("button", { name: "Weitere Aktionen für Milk" }),
  );
  expect(await view.findByRole("menuitem", { name: "Ändern" })).toBeTruthy();
  await fireEvent.click(view.getByRole("menuitem", { name: "Ändern" }));
  const change = within(
    await view.findByRole("dialog", { name: "Regel ändern" }),
  );
  expect(
    change.getByText(
      "Um diese Regel zu ändern, wird sie zuerst ausgeschaltet. Noch wartende Ergänzungen werden abgebrochen.",
    ),
  ).toBeTruthy();
  expect(
    change.getByRole("button", { name: "Ausschalten und ändern" }),
  ).toBeTruthy();
  await fireEvent.click(change.getByRole("button", { name: "Abbrechen" }));
  await fireEvent.click(
    view.getByRole("button", { name: "Weitere Aktionen für Milk" }),
  );
  await fireEvent.click(view.getByRole("menuitem", { name: "Löschen" }));
  const remove = within(
    await view.findByRole("dialog", { name: "Regel löschen?" }),
  );
  expect(
    remove.getByText(
      "Noch wartende Ergänzungen werden abgebrochen. Artikel, die schon auf der Liste sind, bleiben. Das kann nicht rückgängig gemacht werden.",
    ),
  ).toBeTruthy();
  expect(
    remove.getByText("Dein Verlauf wird ebenfalls gelöscht."),
  ).toBeTruthy();
  expect(remove.getByRole("button", { name: "Regel löschen" })).toBeTruthy();
  expect(sayingDu(de)).not.toBeNull();
  await closeAll();

  const formal = household();
  formal.rules = [rule({ enabled: true })];
  const { view: formalView } = await open(formal, "/", "de-x-formal");
  await formalView.findByRole("heading", { name: "Abläufe" });
  await fireEvent.click(
    await formalView.findByRole("button", {
      name: "Weitere Aktionen für Milk",
    }),
  );
  await fireEvent.click(formalView.getByRole("menuitem", { name: "Löschen" }));
  const formalRemove = within(
    await formalView.findByRole("dialog", { name: "Regel löschen?" }),
  );
  expect(
    formalRemove.getByText(
      "Noch wartende Ergänzungen werden abgebrochen. Artikel, die schon auf der Liste sind, bleiben. Das kann nicht rückgängig gemacht werden.",
    ),
  ).toBeTruthy();
  expect(
    formalRemove.getByText("Ihr Verlauf wird ebenfalls gelöscht."),
  ).toBeTruthy();
  expect(sayingDu(deFormal)).toBeNull();
});

test("web_actions_keyboard_and_axe", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, revision: 2 })];
  const { container, view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const menu = await view.findByRole("button", {
    name: "More actions for Milk",
  });
  menu.focus();
  await userEvent.keyboard("{Enter}");
  await waitFor(() => {
    expect(view.getByRole("menu")).toBeTruthy();
  });
  expect(await axeViolations(container)).toEqual([]);
  await userEvent.keyboard("{Enter}");
  const change = await view.findByRole("dialog", { name: "Change rule" });
  await waitFor(() => {
    expect(change.contains(document.activeElement)).toBe(true);
  });
  expect(await axeViolations(container)).toEqual([]);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(menu);
  });
  await userEvent.keyboard("{Enter}");
  await userEvent.keyboard("{ArrowDown}");
  await userEvent.keyboard("{ArrowDown}");
  await userEvent.keyboard("{Enter}");
  const remove = await view.findByRole("dialog", { name: "Delete rule?" });
  await waitFor(() => {
    expect(document.activeElement).toBe(
      within(remove).getByRole("button", { name: "Cancel" }),
    );
  });
  expect(await axeViolations(container)).toEqual([]);
  await userEvent.keyboard("{Tab}");
  await userEvent.keyboard("{Enter}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByText("Rule deleted.")).toBeTruthy();
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "New rule" }),
    );
  });
  await closeAll();

  const edit = household();
  edit.rules = [
    rule(),
    rule(
      { id: `stube:workflows:rule:${secondRuleId}`, label: "Bread" },
      definition({ label: "Bread" }),
    ),
  ];
  const opened = await open(edit, "/");
  await opened.view.findByRole("heading", { name: "Workflows" });
  const editMenu = await opened.view.findByRole("button", {
    name: "More actions for Milk",
  });
  editMenu.focus();
  await userEvent.keyboard("{Enter}");
  await userEvent.keyboard("{Enter}");
  const heading = await opened.view.findByRole("heading", {
    name: "Change rule",
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  await waitFor(() => {
    expect(opened.view.getByLabelText<HTMLInputElement>("Item").value).toBe(
      "Milk",
    );
  });
  expect(await axeViolations(opened.container)).toEqual([]);
  const save = opened.view.getByRole("button", { name: "Save and leave off" });
  save.focus();
  await userEvent.keyboard("{Enter}");
  await opened.view.findByRole("heading", { name: "Workflows" });
  expect(opened.view.queryByText("Rule deleted.")).toBeNull();
});
