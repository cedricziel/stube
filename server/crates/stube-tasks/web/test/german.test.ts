import "../../../../../web/packages/tokens/dist/tokens.css";
import type { MountHandle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { mount } from "../src/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { loadTexts, type Texts } from "../src/texts/index.ts";
import { meta } from "./more.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-20T10:00:00"));
});
afterEach(() => {
  vi.useRealTimers();
});

const account = (end: string) =>
  `stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b${end}`;
const [ME, ANNA] = [account("20"), account("21")];
const shopping = {
  id: "shopping",
  name: "Einkaufen",
  legacy: "shopping",
  revision: 1,
  kind: "shared",
  seen_by: "household",
  can_change: true,
};
const mine = {
  ...shopping,
  id: "mine",
  name: "Private",
  legacy: null,
  kind: "private",
  seen_by: "you",
};
const move = {
  ...mine,
  id: "move",
  name: "Umzug",
  kind: "added",
  owner: ME,
  tasks: 12,
  deletable: true,
};
const left = {
  ...move,
  id: "left",
  name: "Gemeinsamer Garten",
  owner: undefined,
  seen_by: "people",
  people: [ME],
  deletable: false,
  can_change: false,
  can_take_over: true,
};

let handle: MountHandle | undefined;
let el: HTMLElement;
beforeEach(() => {
  el = document.body.appendChild(document.createElement("div"));
});
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  document.body.removeAttribute("style");
  await loadTexts("en");
  await page.viewport(360, 740);
});

async function open(route = "/shopping", locale = "de") {
  const ctx = createTestContext({ session: { accountId: ME, locale }, route });
  const answer = (path: string): unknown[] => {
    if (path.includes("deleted=true")) return [];
    if (path.endsWith("/lists")) return [shopping, mine, move, left];
    if (path.includes("/members"))
      return [
        { id: ME, display_name: "Sam", username: "sam", role: "member" },
        { id: ANNA, display_name: "Anna", username: "anna", role: "member" },
      ];
    if (path.includes("/chores?"))
      return [
        {
          id: "bins",
          title: "Tonne",
          due_on: "2027-01-05",
          assignee: ANNA,
          revision: 1,
        },
        {
          id: "bath",
          title: "Badezimmer putzen",
          due_on: "2027-01-08",
          assignee: null,
          revision: 1,
        },
      ];
    if (path.includes("/shopping?"))
      return [
        { id: "milk", label: "Milch", checked: false, revision: 1 },
        { id: "bread", label: "Brot", checked: true, revision: 1 },
      ];
    return [];
  };
  const fetch = (path: string) =>
    Promise.resolve(
      path.endsWith("/authz/check")
        ? Response.json({ allowed: true })
        : Response.json({ items: answer(path), next_cursor: null }),
    );
  handle = await mount(el, { ...ctx, api: { ...ctx.api, fetch } });
}
const press = async (name: string) => {
  const button = await screen.findByRole<HTMLButtonElement>("button", { name });
  await waitFor(() => {
    expect(button.disabled).toBe(false);
  });
  await fireEvent.click(button);
};
const dialog = async () => screen.findByRole("dialog");

test("opens a task list in German", async () => {
  await page.viewport(1100, 800);
  await open();
  await screen.findByText("Milch");
  expect(el.lang).toBe("de");
  screen.getByRole("heading", { name: "Einkaufen" });
  // The private list has its name from the server.
  screen.getByRole("button", { name: "Privat" });
  screen.getByText(meta("Jede Woche · Anna · 5. Jan."));
  screen.getByRole("heading", { name: "Erledigt (1)" });
  screen.getByRole("checkbox", { name: "Milch erledigen", checked: false });
  screen.getByRole("checkbox", { name: "Brot erledigen", checked: true });
  expect(await axeViolations(el)).toEqual([]);
});

/** How many lines the text of an element takes. */
const linesOf = (element: Element) => {
  const range = document.createRange();
  range.selectNodeContents(element);
  return new Set([...range.getClientRects()].map((box) => Math.round(box.top)))
    .size;
};

test.each([320, 390])("breaks no word on a phone %i wide", async (width) => {
  await page.viewport(width, 740);
  document.body.style.margin = "0";
  await open();
  const task = await screen.findByText("Badezimmer putzen");
  const title = screen.getByRole("heading", { name: "Einkaufen" });
  expect(linesOf(title)).toBe(1);
  const [name] = task.childNodes;
  const line = document.createElement("i");
  name?.replaceWith(line);
  line.append("Badezimmer putzen");
  expect(linesOf(line)).toBe(1);
  expect(el.scrollWidth).toBeLessThanOrEqual(width);
});

test("asks in German before others see a task", async () => {
  await open("/lists/mine");
  await press("Milch bearbeiten");
  await press("Verschieben …");
  await fireEvent.click(
    await screen.findByRole("menuitem", { name: "Einkaufen" }),
  );
  const asked = await dialog();
  expect(asked.textContent).toContain(
    "„Milch“ in die Liste „Einkaufen“ verschieben?",
  );
  expect(asked.textContent).toContain(
    "Dann können alle in diesem Haushalt außer Gästen sie sehen und ändern.",
  );
  within(asked).getByRole("button", { name: "Abbrechen" });
});

test("shares a list in German", async () => {
  await open("/lists/move", "de-x-formal");
  await press("Teilen");
  const asked = await dialog();
  expect(asked.textContent).toContain("„Umzug“ teilen");
  expect(asked.textContent).toContain(
    "Die Liste teilen, umbenennen und löschen kann nur, wer sie angelegt hat.",
  );
  within(asked).getByRole("button", { name: "Fertig" });
});

test("offers a list without an owner in German", async () => {
  await page.viewport(320, 740);
  document.body.style.margin = "0";
  await open("/lists/left", "de-x-formal");
  await screen.findByText(/Sie können sie nur ansehen oder übernehmen\./);
  expect(el.scrollWidth).toBeLessThanOrEqual(320);
  await press("Liste übernehmen");
  const asked = await dialog();
  expect(asked.textContent).toContain("„Gemeinsamer Garten“ übernehmen?");
  expect(asked.textContent).toContain(
    "Danach gehört sie Ihnen, und Sie können ihre Aufgaben ändern und sie teilen, umbenennen und löschen.",
  );
  within(asked).getByRole("button", { name: "Liste übernehmen" });
});

/** Everything it says to a person; the texts that take more than words get real values. */
const spoken = ({
  audience,
  move,
  recent,
  now,
  deleteList,
  leave,
  takeOver,
  ...rest
}: Texts) => [
  rest,
  rest.did.listDeleted("x", true),
  {
    ...audience,
    people: [audience.people(undefined, []), audience.people(4, ["x"])],
  },
  { ...move, seen: "" },
  { ...takeOver, about: "" },
  ...[true, false].flatMap((yes) => [
    move.seen({ by: "people", who: "x", others: yes }),
    move.seen({ by: "household", change: yes }),
    deleteList.about(1, yes),
    leave.household("x", yes),
    audience.you(yes),
    audience.ownerless(yes, !yes),
    takeOver.about(yes),
  ]),
  move.seen({ by: "you" }),
  leave.people("x", undefined, false),
  leave.people("x", undefined, true),
  { ...recent, about: "", severalUntil: recent.severalUntil(["x"], 2, "x") },
  ...(["you", "owner", "guest", "all"] as const).map((who) =>
    recent.about(who),
  ),
  now.once("x", true),
];

test("says Sie everywhere in the formal texts", () => {
  expect(sayingDu(spoken(en))).toBeNull();
  expect(sayingDu(spoken(de))).not.toBeNull();
  expect(sayingDu(spoken(deFormal))).toBeNull();
});
