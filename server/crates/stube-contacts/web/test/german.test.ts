import type { MountHandle } from "@stube/sdk";
import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { mount } from "../src/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { loadTexts, type Texts } from "../src/texts/index.ts";
import {
  ada,
  added,
  Fake,
  own,
  person,
  problem,
  route,
  shop,
  sound,
} from "./fake.ts";

let handle: MountHandle | undefined;
let el: HTMLElement;
beforeEach(() => {
  el = document.body.appendChild(document.createElement("div"));
});
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  await loadTexts("en");
  await page.viewport(360, 740);
});

const robin = person({
  name: "Robin Beispiel",
  first_name: "Robin",
  last_name: "Beispiel",
  phones: [{ id: 0, value: "+49 30 555 0100", label: "home", readable: true }],
  extras: [{ kind: "nickname", label: null, value: "Rob" }],
  unreadable: ["name_parts"],
});

function household(at = "/", locale = "de") {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop }, at, locale);
  fake.put("robin.vcf", robin, own);
  return fake;
}
async function open(fake = household()) {
  handle = await mount(el, fake.ctx);
  return fake;
}
const button = (name: string) => screen.findByRole("button", { name });
const press = async (name: string) => userEvent.click(await button(name));
const menu = async (name: string) => {
  await press("Weitere Aktionen");
  await userEvent.click(await screen.findByRole("menuitem", { name }));
};
const text = (element: Element | null | undefined) =>
  element?.textContent.replace(/\s+/g, " ").trim();

test("opens a person in German", async () => {
  await page.viewport(1100, 800);
  await open(household(route("ada.vcf")));

  expect(await screen.findByText("Ski hut")).toBeTruthy();
  expect(el.lang).toBe("de");
  const shown = el.querySelector("article")?.innerText ?? "";
  for (const words of [
    "Haushalt.",
    "Alle im Haushalt außer Gästen können diesen Kontakt sehen und ändern.",
    "Telefon",
    "Mobil",
    "Arbeit",
    "Choir",
    "Zuhause",
    "1 Example Street\nHouse B\n62701 Springfield\nIL\nUSA",
    "12. April",
    "Notizen",
    "Webseite",
  ])
    expect(shown).toContain(words);
  for (const name of [
    "Bearbeiten",
    "Aktionen für Dr. Ada Example",
    "Nach Privat verschieben",
  ])
    expect(screen.getByRole("button", { name })).toBeTruthy();
  expect(
    screen.getByText(/^Kontakte mit dem Hinweis „Privat“ siehst nur du\./),
  ).toBeTruthy();
  await sound(el);
});

test("names in German what another app saved", async () => {
  await open(household("/contact/1111/robin.vcf"));
  const more = await screen.findByRole("region", { name: "Weiteres" });
  expect(text(more)).toBe("Weiteres Spitzname Rob");
  expect(
    text(screen.getByRole("region", { name: "Über diesen Kontakt" })),
  ).toBe(
    "Über diesen Kontakt Teile des Namens Von einer anderen App gespeichert",
  );
});

test("adds a contact in German and says what is missing", async () => {
  await open();
  await press("Neuer Kontakt");
  const form = within(
    await screen.findByRole("form", { name: "Neuer Kontakt" }),
  );
  await userEvent.click(form.getByRole("button", { name: "Speichern" }));
  expect(form.getByText(de.form.noName)).toBeTruthy();
  const number = within(form.getByRole("group", { name: "Nummer 1" }));
  expect(
    number.getByRole("button", { name: "Nummer 1 entfernen" }),
  ).toBeTruthy();
  expect(text(number.getByRole("combobox", { name: "Bezeichnung" }))).toBe(
    "Mobil",
  );
  await sound(el);
});

test("says in German what the person had entered when someone was faster", async () => {
  const fake = await open(household(route("ada.vcf")));
  await press("Bearbeiten");
  await userEvent.fill(await screen.findByLabelText("Firma"), "Neue Firma");
  await press("Foto entfernen");
  fake.put("ada.vcf", { ...ada, notes: "" });
  await press("Speichern");
  const alert = await screen.findByRole("alert");
  expect(alert.innerText.split(/\n+/)).toEqual([
    de.form.newer,
    "Das hattest du eingegeben:",
    "Firma",
    "Neue Firma",
    "Foto",
    "(entfernt)",
  ]);
});

test("says in German that the server refused", async () => {
  const fake = await open();
  await screen.findByRole("option", { name: /Ada/ });
  fake.refuses = 403;
  await menu("Neu laden");
  expect(text(await screen.findByRole("alert"))).toBe(
    "Das ging nicht: „Refused“",
  );
});

test("says in German what an import would do", async () => {
  const fake = await open();
  await menu("Kontakte importieren");
  const note = { line: 4, name: "", reason: "no_name" };
  fake.next.push(() =>
    Response.json({
      counts: {
        added: 2,
        unchanged: 1,
        kept: 1,
        replaced: 0,
        left_out: 1,
        filled: 0,
        converted: 0,
      },
      different: [{ line: 9, name: "Ada", reason: "different" }],
      left_out: [note],
      filled: [],
    }),
  );
  await userEvent.upload(
    await screen.findByLabelText("Kontaktdatei"),
    new File(["BEGIN:VCARD"], "kontakte.vcf", { type: "text/vcard" }),
  );
  expect(
    await screen.findByText(/^2 Kontakte kommen zu Privat hinzu\./),
  ).toBeTruthy();
  const said = text(el.querySelector(".preview"));
  expect(said).toContain("1 ist schon da. 1 lässt sich nicht hinzufügen.");
  expect(said).toContain("1 Kontakt ist schon da, in der Datei aber anders");
  expect(said).toContain("1 Kontakt wird ausgelassen");
  expect(said).toContain(
    "Ohne Namen Auch Firma, E-Mail und Nummer fehlen · Zeile 4",
  );
  expect(await button("2 Kontakte hinzufügen")).toBeTruthy();
});

test("quotes the server in German when a name is refused", async () => {
  const fake = await open();
  await menu("Neues Adressbuch");
  await userEvent.fill(await screen.findByLabelText("Name"), "Verein");
  fake.next.push(() =>
    problem(422, "Validation failed", {
      type: "urn:stube:problem:validation",
      errors: [{ pointer: "/name", detail: "is taken" }],
    }),
  );
  await press("Adressbuch hinzufügen");
  expect(await screen.findByText("Der Server meldet: „is taken“")).toBeTruthy();
});

test("keeps the keyboard in the list and on the first field", async () => {
  await open(household(route("ada.vcf")));
  await press("Zurück zu den Kontakten");
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("role")).toBe("listbox");
  });
  await press("Neuer Kontakt");
  expect(document.activeElement).toBe(await screen.findByLabelText("Vorname"));
  await press("Abbrechen");
  await waitFor(() => {
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "Neuer Kontakt" }),
    );
  });
});

test.each([
  ["the list", "/", undefined],
  ["a contact", route("ada.vcf"), undefined],
  ["the form", route("ada.vcf"), "Bearbeiten"],
])("fits %s in German on a small phone", async (_, at, pressed) => {
  await page.viewport(320, 640);
  const fake = household(at);
  fake.books.push({ id: added, kind: "added", name: "Verein", contacts: 0 });
  await open(fake);
  if (pressed) {
    await press(pressed);
    await screen.findByLabelText("Angezeigter Name");
  } else await screen.findByText(at === "/" ? /siehst nur du\./ : "Ski hut");
  await sound(el);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(320);
});

/** What the texts with a choice say for each of them. */
const spoken = (texts: Texts) => [
  texts,
  texts.notices.changed(false, false),
  texts.audience.you("contacts"),
  texts.books.from(undefined, true),
  texts.leave.people("x", undefined),
  texts.leave.ownerless("x"),
  texts.did.bookTaken("x"),
  texts.audience.left(true),
  texts.takeOver.description(false),
  texts.audience.people([], 2),
  texts.recent.description("x"),
  texts.recent.full("x"),
  texts.recent.signedOut,
  texts.recent.unknown,
  texts.recent.replaces,
  texts.recent.question("x"),
];

test("names the people of an address book, shares it and asks before it goes", async () => {
  const fake = household();
  fake.books.push({
    id: added,
    kind: "added",
    name: "Verein",
    contacts: 3,
    seen_by: "people",
    people: ["stube:core:account:heidi"],
  });
  await open(fake);
  await press("Alle 3 Adressbücher");
  expect(await screen.findByText("Du und 1 weitere Person")).toBeTruthy();
  await press("Mehr zu Verein");
  await userEvent.click(
    screen.getByRole("menuitem", { name: "Adressbuch teilen" }),
  );
  expect(await screen.findByText(de.share.about)).toBeTruthy();
  await press("Fertig");
  await press("Alle 3 Adressbücher");
  await press("Mehr zu Verein");
  await userEvent.click(screen.getByRole("menuitem", { name: "Löschen" }));
  expect(
    await screen.findByText(
      /^Das Adressbuch mit 3 Kontakten wird gelöscht, auch auf deinen Handys\. Die anderen sehen es dann nicht mehr\./,
    ),
  ).toBeTruthy();
});

test("speaks to a person who chose Sie", async () => {
  await page.viewport(1100, 800);
  await open(household("/contact/1111/robin.vcf", "de-x-formal"));
  expect(
    await screen.findByText(/^Diesen Kontakt sehen in Stube nur Sie\./, {
      exact: false,
    }),
  ).toBeTruthy();
  expect(sayingDu(spoken(de))).not.toBeNull();
  expect(sayingDu(spoken(deFormal))).toBeNull();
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
  expect(same.map(([, words]) => words)).toEqual([
    "Fax",
    "Pager",
    "Name",
    "Name",
    "Optional",
    "Name",
  ]);
});

test("takes over an address book in German", async () => {
  const fake = household();
  const left = { seen_by: "people", can_change: false, can_take_over: true };
  const verein = { id: added, kind: "added", name: "Verein", contacts: 3 };
  fake.books.push({ ...verein, ...left } as (typeof fake.books)[number]);
  await open(fake);
  await press("Alle 3 Adressbücher");
  await screen.findByText("Gehört niemandem mehr, nur zum Ansehen");
  await press("Mehr zu Verein");
  const takeOver = { name: "Adressbuch übernehmen" };
  await userEvent.click(screen.getByRole("menuitem", takeOver));
  await screen.findByText(de.takeOver.description(false));
  await sound(el);
  await press(takeOver.name);
  await waitFor(() => {
    expect(fake.ctx.calls.toast[0]?.message).toBe("Verein gehört jetzt dir");
  });
});
