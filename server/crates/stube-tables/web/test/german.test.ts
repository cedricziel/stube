import type { MountHandle } from "@stube/sdk";
import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { mount } from "../src/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { loadTexts } from "../src/texts/index.ts";
import {
  choose,
  dateField,
  drill,
  Fake,
  graceAccount,
  heidiAccount,
  inventory,
  memberOf,
  nameField,
  priceField,
  problem,
  selfAccount,
  tableId,
} from "./fake.ts";

let handle: MountHandle | undefined;
let el: HTMLElement;
beforeEach(async () => {
  await page.viewport(1100, 800);
  el = document.body.appendChild(document.createElement("div"));
});
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  await loadTexts("en");
  await page.viewport(360, 740);
});

function household() {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [structuredClone(drill)]);
  fake.members = [
    memberOf(selfAccount, "Sam", "sam"),
    memberOf(graceAccount, "Grace", "grace"),
    memberOf(heidiAccount, "Heidi", "heidi"),
  ];
  return fake;
}
async function open(fake = household(), route = "/", locale = "de") {
  handle = await mount(el, fake.context(route, locale));
  return fake;
}
const TABLE = `/table/${tableId}`;
const NO_THOUSANDS = "Bitte ohne Tausenderpunkt, zum Beispiel 1234,50.";
const press = async (name: string) =>
  userEvent.click(await screen.findByRole("button", { name }));
const dialog = async () => within(await screen.findByRole("dialog"));

test("opens a table in German", async () => {
  await open();
  expect(await screen.findByRole("heading", { name: "Tabellen" })).toBeTruthy();
  expect(el.lang).toBe("de");
  expect(screen.getByText("Eigene Tabelle")).toBeTruthy();
  await press("Inventory");

  expect(await screen.findByText("Drill")).toBeTruthy();
  expect(screen.getByRole("cell", { name: "Ja" })).toBeTruthy();
  for (const name of ["Alle Tabellen", "Neue Zeile", "Zeile Drill öffnen"])
    expect(await screen.findByRole("button", { name })).toBeTruthy();
  await press("Weitere Aktionen");
  for (const name of [
    "Neu laden",
    "Tabelle umbenennen",
    "Teilen",
    "Exportieren",
    "Als App anbieten",
  ])
    expect(await screen.findByRole("menuitem", { name })).toBeTruthy();
  await userEvent.keyboard("{Escape}");
  await press("Spalten");
  expect(screen.getByText("Ja oder Nein")).toBeTruthy();
  expect(await axeViolations(el)).toEqual([]);
});

test("lists long column names in a narrow window", async () => {
  await page.viewport(320, 640);
  const fake = household();
  fake.tables = [
    {
      ...inventory,
      fields: inventory.fields.map((field) => ({
        ...field,
        name: `Aufbewahrungsort ${field.name}`,
      })),
    },
  ];
  await open(fake, TABLE);
  await press("Spalten");
  const list = screen.getByRole("list", { name: "Spalten der Tabelle" });
  expect(list.getBoundingClientRect().right).toBeLessThanOrEqual(320);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(320);
});

test("shows the whole order of a sort in a narrow window", async () => {
  await page.viewport(320, 640);
  await open(household(), TABLE);
  await press("Filtern und sortieren");
  const order = await screen.findByRole("combobox", { name: "Reihenfolge" });
  const words = document.createRange();
  words.selectNodeContents(order.firstElementChild ?? order);
  const lines = [...words.getClientRects()].filter(({ width }) => width > 1);
  expect(order.textContent).toContain("Aufsteigend");
  expect(new Set(lines.map(({ top }) => Math.round(top))).size).toBe(1);
});

test("filters a column of yes and no in German", async () => {
  const fake = await open(household(), TABLE);
  await screen.findByText("Drill");
  const search = screen.getByRole("search", { name: "Filtern und sortieren" });
  await userEvent.click(
    within(search).getByRole("combobox", { name: "Spalte filtern" }),
  );
  await userEvent.click(await screen.findByRole("option", { name: "Insured" }));
  const value = screen.getByLabelText("Gesuchter Wert");
  await userEvent.type(value, "vielleicht");
  expect(await screen.findByText("Gib „ja“ oder „nein“ ein.")).toBeTruthy();
  for (const [typed, sent] of [
    ["Nein", "false"],
    ["ja", "true"],
  ] as const) {
    await userEvent.fill(value, typed);
    await waitFor(() => {
      expect(fake.sent.at(-1)?.search.get("filter_value")).toBe(sent);
    });
  }
});

test("shows in German what somebody else changed in a row", async () => {
  const fake = await open(household(), TABLE);
  await press("Zeile Drill öffnen");
  const row = await dialog();
  await userEvent.fill(row.getByLabelText("Name"), "Bohrer");
  await userEvent.click(row.getByLabelText("Insured"));
  await userEvent.click(row.getByLabelText("Insured"));
  const cells = { ...drill.cells };
  // eslint-disable-next-line @typescript-eslint/no-dynamic-delete -- an empty cell is not there
  delete cells[nameField];
  fake.rows.set(tableId, [{ ...drill, revision: 2, cells }]);
  await userEvent.click(row.getByRole("button", { name: "Speichern" }));
  expect((await row.findByRole("alert")).textContent).toBe(de.row.conflict);
  await userEvent.click(row.getByRole("button", { name: "Neu laden" }));
  expect(
    await row.findByText("Jetzt leer in der gespeicherten Zeile."),
  ).toBeTruthy();
});

test("shows numbers and dates the German way and keeps every digit", async () => {
  const fake = household();
  const long = "-9876543210123456789.1200";
  const cells = {
    ...drill.cells,
    [priceField]: { kind: "decimal", value: long } as const,
  };
  fake.rows.set(tableId, [{ ...drill, cells }]);
  await open(fake, TABLE);
  expect(
    await screen.findByRole("cell", { name: "-9876543210123456789,1200" }),
  ).toBeTruthy();
  expect(screen.getByRole("cell", { name: "05.01.2027" })).toBeTruthy();

  await press("Zeile Drill öffnen");
  const row = await dialog();
  const price = row.getByLabelText("Price");
  expect((price as HTMLInputElement).value).toBe("-9876543210123456789,1200");
  const save = row.getByRole("button", { name: "Speichern" });
  await userEvent.fill(price, long);
  expect((save as HTMLButtonElement).disabled).toBe(true);
  await userEvent.fill(price, "12,50");
  await userEvent.click(save);
  await waitFor(() => {
    expect(fake.rows.get(tableId)?.[0]?.cells[priceField]).toEqual({
      kind: "decimal",
      value: "12.50",
    });
  });
  expect(fake.rows.get(tableId)?.[0]?.cells[dateField]).toEqual(
    drill.cells[dateField],
  );
});

test("asks for a number without a point for thousands before it sends anything", async () => {
  const fake = await open(household(), TABLE);
  await press("Zeile Drill öffnen");
  const row = await dialog();
  const price = row.getByLabelText("Price");
  await userEvent.fill(price, "1.234");
  await userEvent.click(row.getByRole("button", { name: "Speichern" }));
  expect(await row.findByText(NO_THOUSANDS)).toBeTruthy();
  expect(price.getAttribute("aria-invalid")).toBe("true");
  expect(fake.sent.some(({ method }) => method === "PATCH")).toBe(false);
  await userEvent.fill(price, "1234,50");
  expect(row.queryByText(NO_THOUSANDS)).toBeNull();
  await userEvent.click(row.getByRole("button", { name: "Speichern" }));
  expect(await screen.findByRole("cell", { name: "1234,50" })).toBeTruthy();
});

test("filters by a number written the German way", async () => {
  const fake = await open(household(), TABLE);
  await screen.findByText("Drill");
  await userEvent.click(
    screen.getByRole("combobox", { name: "Spalte filtern" }),
  );
  await userEvent.click(await screen.findByRole("option", { name: "Price" }));
  const value = screen.getByLabelText("Gesuchter Wert");
  await userEvent.fill(value, "12,30");
  await waitFor(() => {
    expect(fake.sent.at(-1)?.search.get("filter_value")).toBe("12.30");
  });
  const asked = fake.sent.length;
  await userEvent.fill(value, "1.234,50");
  expect(await screen.findByText(NO_THOUSANDS)).toBeTruthy();
  expect(fake.sent).toHaveLength(asked);
});

test("reads a typed number only when it can mean one thing", () => {
  const { typedDecimal } = de.values;
  for (const [typed, value] of [
    ["12,50", "12.50"],
    ["12.50", "12.50"],
    ["-0,5", "-0.5"],
    ["0.125", "0.125"],
    ["1234.567", "1234.567"],
    ["1,234", "1.234"],
    ["7", "7"],
    // The server says what is wrong with anything else.
    ["zwölf", "zwölf"],
  ])
    expect(typedDecimal(typed ?? "")).toEqual({ value });
  for (const typed of ["1.234", "-12.345", "1.234,50", "1.234.567"])
    expect(typedDecimal(typed)).toEqual({ problem: NO_THOUSANDS });
});

test("shows in German which number and date somebody else saved", async () => {
  const fake = await open(household(), TABLE);
  await press("Zeile Drill öffnen");
  const row = await dialog();
  await userEvent.fill(row.getByLabelText("Price"), "15,00");
  await userEvent.fill(row.getByLabelText("Bought"), "2027-03-01");
  const cells = {
    ...drill.cells,
    [priceField]: { kind: "decimal", value: "79.90" } as const,
    [dateField]: { kind: "date", value: "2027-02-14" } as const,
  };
  fake.rows.set(tableId, [{ ...drill, revision: 2, cells }]);
  await userEvent.click(row.getByRole("button", { name: "Speichern" }));
  await userEvent.click(await row.findByRole("button", { name: "Neu laden" }));
  for (const saved of ["79,90", "14.02.2027"])
    expect(
      await row.findByText(`Jetzt „${saved}“ in der gespeicherten Zeile.`),
    ).toBeTruthy();
});

test("shares a table in German", async () => {
  const fake = household();
  await open(fake, TABLE);
  await choose(screen, "Teilen");
  const share = await dialog();
  expect(await share.findByText("Diese Tabelle siehst nur du.")).toBeTruthy();
  await userEvent.click(await share.findByRole("combobox", { name: "Person" }));
  await userEvent.click(await screen.findByRole("option", { name: "Grace" }));
  await userEvent.click(share.getByRole("button", { name: "Teilen" }));
  const access = await share.findByRole("combobox", {
    name: "Zugriff für Grace",
  });
  expect(access.textContent).toContain("Ansehen");
  expect(await axeViolations(el)).toEqual([]);
});

test("offers a table as an app and exports it in German", async () => {
  const fake = await open(household(), TABLE);
  await choose(screen, "Als App anbieten");
  await userEvent.click(
    (await dialog()).getByRole("button", { name: "Anbieten" }),
  );
  await choose(screen, "App entfernen");
  expect((await dialog()).getByText(de.app.aboutRemove)).toBeTruthy();
  await userEvent.click(
    (await dialog()).getByRole("button", { name: "Abbrechen" }),
  );
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  fake.archive = new Response("", {
    headers: { "Content-Type": "application/zip" },
  });
  await choose(screen, "Exportieren");
  const saving = await dialog();
  await userEvent.click(saving.getByRole("button", { name: "ZIP speichern" }));
  expect((await saving.findByRole("alert")).textContent).toBe(de.export.empty);
});

test("says in German what the server and the browser refuse", async () => {
  const fake = household();
  await open(fake, TABLE);
  await choose(screen, "Exportieren");
  const saving = await dialog();
  const save = saving.getByRole("button", { name: "ZIP speichern" });
  for (const [answer, words] of [
    [
      () => problem(409, "urn:stube:problem:conflict", "Conflict"),
      "Das ging nicht: „Conflict“",
    ],
    [
      () => {
        throw new TypeError("Failed to fetch");
      },
      de.export.failed,
    ],
  ] as const) {
    fake.archive = answer;
    await userEvent.click(save);
    await waitFor(() => {
      expect(saving.getByRole("alert").textContent).toBe(words);
    });
  }
});

test("speaks to a person who chose Sie", async () => {
  await open(new Fake(), "/", "de-x-formal");
  expect(await screen.findByText(deFormal.list.start)).toBeTruthy();
  expect(sayingDu(de)).not.toBeNull();
  expect(sayingDu(deFormal)).toBeNull();
});

/** The fixed texts of a catalogue by their path. */
function said(texts: object, path = ""): [string, string][] {
  return Object.entries(texts).flatMap(([key, value]: [string, unknown]) => {
    const at = path + key;
    if (typeof value === "string") return [[at, value]];
    if (typeof value === "object" && value) return said(value, `${at}.`);
    return [];
  });
}

test("translates every text", () => {
  const english = new Map(said(en));
  const same = said(de).filter(([at, words]) => english.get(at) === words);
  expect(same.map(([, words]) => words)).toEqual(["Text", "Person"]);
});
