import { readFileSync } from "node:fs";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { pathId } from "../src/api.ts";
import { mount } from "./mount.ts";
import {
  DIGITS,
  type Paperwork,
  draftOf,
  isEmpty,
  readAmount,
  showAmount,
  valuesOf,
} from "../src/paperwork.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
  problem,
} from "./fixtures.ts";

let cleanup: (() => unknown) | undefined;
afterEach(async () => {
  await cleanup?.();
  cleanup = undefined;
  localStorage.clear();
  document.body.replaceChildren();
});

const BILL: Paperwork = {
  supplier: "Stadtwerke",
  document_date: "2026-11-03",
  amount_minor: 8420,
  currency: "EUR",
};
const empty: Paperwork = {
  supplier: null,
  document_date: null,
  amount_minor: null,
  currency: null,
};

/** A file whose values the server keeps under a version, as the real one does. */
async function details(
  start: {
    paperwork?: Paperwork | null;
    can_edit?: boolean;
    suggested?: Paperwork | null;
  } = {},
) {
  const file = node(fileId(40), "Letter.pdf", {
    media_type: "application/pdf",
  });
  const path = `/api/files/v1/nodes/${pathId(file.id)}/paperwork`;
  const server = {
    paperwork: start.paperwork ?? null,
    version: 1,
    can_edit: start.can_edit ?? true,
    writes: [] as { method: string; etag: string | null; body: unknown }[],
    /** Runs once before the next write is answered. */
    before: undefined as (() => Response | undefined) | undefined,
    /** Holds back the answer to the next read. */
    hold: undefined as Promise<void> | undefined,
    /** Whether reads fail. */
    down: false,
    /** Loses the answer to the next write that is done. */
    lose: false,
  };
  const answer = () =>
    Response.json({
      paperwork: server.paperwork,
      etag: `"${String(server.version)}"`,
      can_edit: server.can_edit,
      suggested:
        server.paperwork && !isEmpty(server.paperwork)
          ? null
          : (start.suggested ?? null),
    });
  const ctx = filesContext({
    api: { ...SPACES, ...folder(node(HOME, ""), [file]) },
  });
  const fetch = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = async (url, init) => {
    if (url !== path) return fetch(url, init);
    const method = init?.method ?? "GET";
    if (method === "GET") {
      const { hold } = server;
      server.hold = undefined;
      await hold;
      init?.signal?.throwIfAborted();
      return server.down
        ? problem(503, "urn:stube:problem:unavailable")
        : answer();
    }
    const etag = new Headers(init?.headers).get("if-match");
    const body = init?.body
      ? (JSON.parse(init.body as string) as Paperwork)
      : null;
    server.writes.push({ method, etag, body });
    const refused = server.before?.();
    server.before = undefined;
    if (refused) return refused;
    if (method === "PUT" && etag !== `"${String(server.version)}"`)
      return problem(412, "urn:stube:problem:precondition-failed");
    server.paperwork = body;
    server.version++;
    if (server.lose) {
      server.lose = false;
      throw new TypeError("Connection lost");
    }
    return method === "PUT" ? answer() : new Response(null, { status: 204 });
  };
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(el, ctx);
  cleanup = () => handle.unmount();
  fireEvent.click(await screen.findByText("Letter.pdf"));
  fireEvent.click(screen.getByRole("button", { name: "Details" }));
  await screen.findByRole("complementary", { name: "Details" });
  return server;
}

const section = (): Promise<HTMLElement> =>
  screen.findByRole("region", { name: "Paperwork" });
const text = async (): Promise<string> =>
  (await section()).textContent.replace(/\s+/g, " ");
async function click(name: string): Promise<void> {
  fireEvent.click(await within(await section()).findByRole("button", { name }));
}
async function type(label: string, value: string): Promise<void> {
  const field = await within(await section()).findByLabelText(label);
  fireEvent.focus(field);
  fireEvent.input(field, { target: { value } });
  fireEvent.blur(field);
}

describe("an_amount_is_read_as_people_write_it", () => {
  it.each([
    ["84,20", "EUR", 8420],
    ["84.20", "EUR", 8420],
    ["84.2", "EUR", 8420],
    ["84", "EUR", 8400],
    ["84,-", "EUR", 8400],
    ["84.–", "CHF", 8400],
    ["0,07", "EUR", 7],
    [",50", "EUR", 50],
    ["1.234,50", "EUR", 123450],
    ["1,234.50", "USD", 123450],
    ["1 234,50", "EUR", 123450],
    ["1’234.50", "CHF", 123450],
    ["1.234", "EUR", 123400],
    ["1.234.567", "EUR", 123456700],
    ["1,23,456.70", "INR", 12345670],
    ["84,20 €", "EUR", 8420],
    ["€ 84.20", "EUR", 8420],
    ["84.20 eur", "EUR", 8420],
    ["-12,50", "EUR", -1250],
    ["−€12.50", "EUR", -1250],
    ["-0", "EUR", 0],
    ["8420", "JPY", 8420],
    ["8,420", "JPY", 8420],
    ["1.234", "KWD", 1234],
    ["1.234.567", "KWD", 1234567000],
    // Past the point where floating point numbers lose a cent.
    ["90071992547409,91", "EUR", 9007199254740991],
    ["1,15", "EUR", 115],
  ])("%s %s", (typed, currency, minor) => {
    expect(readAmount(typed, currency)).toBe(minor);
  });

  it.each([
    ["84,205,1", "EUR"],
    ["84.2055", "EUR"],
    ["0.500", "EUR"],
    ["1.23.45", "EUR"],
    ["1.234,50.10", "EUR"],
    ["12.34,567", "EUR"],
    ["84.20", "JPY"],
    ["$84.20", "EUR"],
    ["84,20-", "EUR"],
    ["84 or so", "EUR"],
    ["1e3", "EUR"],
    ["--5", "EUR"],
    ["-", "EUR"],
    ["90071992547409,92", "EUR"],
    ["84", "XXX"],
  ])("%s %s is refused", (typed, currency) => {
    expect(readAmount(typed, currency)).toBeUndefined();
  });

  it("the field shows a saved amount so that it reads the same again", () => {
    for (const locale of ["en", "de", "fr", "de-CH", "ar"])
      for (const [currency, digits] of [
        ["EUR", 2],
        ["JPY", 0],
        ["KWD", 3],
      ] as const)
        for (const amount of [
          0,
          7,
          -7,
          1000,
          8420,
          123456789,
          Number.MAX_SAFE_INTEGER,
        ]) {
          expect(DIGITS.get(currency)).toBe(digits);
          const values = { ...empty, amount_minor: amount, currency };
          expect(valuesOf(draftOf(values, locale))).toEqual(values);
        }
    expect(showAmount(Number.MAX_SAFE_INTEGER, "EUR", "en")).toBe(
      "€90,071,992,547,409.91",
    );
    expect(showAmount(-7, "EUR", "en")).toBe("-€0.07");
  });

  it("knows the currencies of the server, with their digits", () => {
    const source = readFileSync(
      `${import.meta.dirname}/../../src/paperwork.rs`,
      "utf8",
    );
    const table =
      /const CURRENCIES[^=]*= \[([\s\S]*?)\n\];/.exec(source)?.[1] ?? "";
    const server = [...table.matchAll(/\(\s*(\d),\s*"([^"]*)"/g)].flatMap(
      ([, digits, codes]) =>
        (codes ?? "")
          .replaceAll("\\", " ")
          .trim()
          .split(/\s+/)
          .map((code) => [code, Number(digits)]),
    );
    expect(server.length).toBeGreaterThan(150);
    expect([...DIGITS].sort()).toEqual(server.sort());
  });
});

it("a_bill_gets_its_values_and_shows_them", async () => {
  const server = await details();
  await click("Add sender, date and amount");
  const form = await section();
  await waitFor(() => {
    expect(document.activeElement).toBe(within(form).getByLabelText("Sender"));
  });
  expect(
    within(form).getByRole<HTMLButtonElement>("button", { name: "Save" })
      .disabled,
  ).toBe(true);
  await type("Sender", " Stadtwerke ");
  await type("Date on it", "2026-11-03");
  await type("Amount", "84,2o");
  expect(await text()).toContain("Enter an amount such as €84.20.");
  expect(await axeViolations(form)).toEqual([]);
  await type("Amount", "1.084,20");
  expect(await text()).toContain("This is €1,084.20.");
  await type("Amount", "84,20");
  await click("Save");

  await waitFor(async () => {
    expect(await text()).toContain("Saved.");
  });
  expect(server.writes).toEqual([{ method: "PUT", etag: '"1"', body: BILL }]);
  expect(await text()).toContain("Stadtwerke");
  expect(await text()).toContain("Nov 3, 2026");
  expect(await text()).toContain("€84.20");
  expect(await axeViolations(await section())).toEqual([]);

  await click("Edit");
  await click("Remove from paperwork");
  await waitFor(() => {
    expect(server.paperwork).toBeNull();
  });
  await waitFor(async () => {
    expect(await text()).toContain("Add sender, date and amount");
  });
  expect(await text()).not.toContain("Stadtwerke");
});

it("a_viewer_sees_no_edit", async () => {
  await details({ paperwork: BILL, can_edit: false });
  expect(await text()).toContain("€84.20");
  expect(within(await section()).queryAllByRole("button")).toEqual([]);
});

it("a viewer of a file without values sees nothing", async () => {
  const server = await details({ can_edit: false });
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.queryByRole("region", { name: "Paperwork" })).toBeNull();
  expect(server.writes).toEqual([]);
});

it("someone_else_changed_it_first", async () => {
  const server = await details({ paperwork: BILL });
  await click("Edit");
  await type("Amount", "90");
  server.before = () => {
    server.paperwork = { ...BILL, supplier: "Waterworks" };
    server.version++;
    return undefined;
  };
  await click("Save");

  const alert = await within(await section()).findByRole("alert");
  expect(alert.textContent).toContain("Someone else changed this meanwhile");
  expect(alert.textContent).toContain("Waterworks, Nov 3, 2026, €84.20");
  // Nothing is overwritten, and nothing typed is lost.
  expect(server.paperwork).toMatchObject({
    supplier: "Waterworks",
    amount_minor: 8420,
  });
  expect(
    within(await section()).getByLabelText<HTMLInputElement>("Amount").value,
  ).toBe("90");

  await click("Save");
  await waitFor(() => {
    expect(server.paperwork).toEqual({ ...BILL, amount_minor: 9000 });
  });
});

it("a rename in between does not get in the way", async () => {
  const server = await details({ paperwork: BILL });
  await click("Edit");
  await type("Sender", "Waterworks");
  server.before = () => {
    server.version++;
    return undefined;
  };
  await click("Save");
  await waitFor(() => {
    expect(server.paperwork).toEqual({ ...BILL, supplier: "Waterworks" });
  });
});

it("a lost answer is no conflict with oneself", async () => {
  const server = await details();
  await click("Add sender, date and amount");
  await type("Sender", "Stadtwerke");
  server.lose = true;
  await click("Save");
  const alert = await within(await section()).findByRole("alert");
  expect(alert.textContent).toContain(
    "Could not confirm that it was saved. Try again.",
  );
  await click("Save");
  await waitFor(async () => {
    expect(await text()).toContain("Saved.");
  });
  expect(server.version).toBe(2);
});

it("access that ended meanwhile is said and saves nothing", async () => {
  const server = await details({ paperwork: BILL });
  await click("Edit");
  await type("Sender", "Waterworks");
  server.before = () => problem(403, "urn:stube:problem:forbidden");
  await click("Save");
  const alert = await within(await section()).findByRole("alert");
  expect(alert.textContent).toBe(
    "You can no longer change this file. Nothing was saved.",
  );
  expect(server.paperwork).toEqual(BILL);
});

describe("removing can be undone", () => {
  async function removed(start: Paperwork = BILL) {
    const server = await details({ paperwork: start });
    await click("Edit");
    await click("Remove from paperwork");
    await waitFor(async () => {
      expect(await text()).toContain("Removed. The file is still here.");
    });
    expect(server.paperwork).toBeNull();
    return server;
  }

  it("undo_brings_the_values_back", async () => {
    const server = await removed();
    expect(await axeViolations(await section())).toEqual([]);
    await click("Undo");
    await waitFor(async () => {
      expect(await text()).toContain("Undone.");
    });
    expect(server.paperwork).toEqual(BILL);
    expect(await text()).toContain("€84.20");
    expect(
      within(await section()).queryByRole("button", { name: "Undo" }),
    ).toBeNull();
    expect(document.activeElement).toBe(
      within(await section()).getByRole("button", { name: "Edit" }),
    );
  });

  it("closing_the_details_at_once_removes_them_all_the_same", async () => {
    const server = await details({ paperwork: BILL });
    await click("Edit");
    let go = (): void => undefined;
    server.hold = new Promise((resolve) => {
      go = resolve;
    });
    await click("Remove from paperwork");
    fireEvent.click(screen.getByRole("button", { name: "Details" }));
    await waitFor(() => {
      expect(
        screen.queryByRole("complementary", { name: "Details" }),
      ).toBeNull();
    });
    go();
    await waitFor(() => {
      expect(server.paperwork).toBeNull();
    });
  });

  it("removed_values_are_gone_from_the_page_when_reading_again_fails", async () => {
    const server = await details({ paperwork: BILL });
    await click("Edit");
    server.before = () => {
      server.down = true;
      return undefined;
    };
    await click("Remove from paperwork");
    await waitFor(async () => {
      expect(await text()).toContain("Removed. The file is still here.");
    });
    expect(await text()).not.toContain("Stadtwerke");
    server.down = false;
    await click("Undo");
    await waitFor(async () => {
      expect(await text()).toContain("Undone.");
    });
    expect(server.paperwork).toEqual(BILL);
  });

  it("brings back the values that were removed, not older ones on the screen", async () => {
    const server = await details({ paperwork: BILL });
    await click("Edit");
    server.paperwork = { ...BILL, supplier: "Waterworks" };
    server.version++;
    await click("Remove from paperwork");
    await click("Undo");
    await waitFor(() => {
      expect(server.paperwork).toEqual({ ...BILL, supplier: "Waterworks" });
    });
  });

  it("a rename in between does not get in the way", async () => {
    const server = await removed();
    server.version++;
    await click("Undo");
    await waitFor(() => {
      expect(server.paperwork).toEqual(BILL);
    });
  });

  it("undo_overwrites_nobody", async () => {
    const server = await removed();
    const theirs = { ...BILL, supplier: "Waterworks" };
    server.paperwork = theirs;
    server.version++;
    await click("Undo");
    await waitFor(async () => {
      expect(await text()).toContain(
        "Someone else added values meanwhile. They were kept.",
      );
    });
    expect(server.paperwork).toEqual(theirs);
    expect(await text()).toContain("Waterworks");
    expect(
      within(await section()).queryByRole("button", { name: "Undo" }),
    ).toBeNull();
  });

  it("can be tried again when it fails", async () => {
    const server = await removed();
    server.before = () => problem(503, "urn:stube:problem:unavailable");
    await click("Undo");
    await waitFor(async () => {
      expect(await text()).toContain(
        "Could not confirm that it was saved. Try again.",
      );
    });
    await click("Undo");
    await waitFor(() => {
      expect(server.paperwork).toEqual(BILL);
    });
  });
});

describe("suggestions", () => {
  const suggested = BILL;
  const field = async (label: string): Promise<HTMLInputElement> =>
    within(await section()).findByLabelText<HTMLInputElement>(label);
  const hint = async (label: string): Promise<string> => {
    const id = (await field(label)).getAttribute("aria-describedby");
    return (id && document.getElementById(id)?.textContent) ?? "";
  };

  it("a_suggestion_is_marked_and_not_saved_alone", async () => {
    const server = await details({ suggested });
    // Most files are no letters, so nothing opens or shows by itself.
    expect(await text()).not.toMatch(/Stadtwerke|Suggested/);
    await click("Add sender, date and amount");
    expect((await field("Sender")).value).toBe("Stadtwerke");
    expect((await field("Date on it")).value).toBe("2026-11-03");
    expect((await field("Amount")).value).toBe("84.20");
    for (const label of ["Sender", "Date on it", "Amount"])
      expect(await hint(label)).toBe("Suggested");
    expect(await axeViolations(document.body)).toEqual([]);

    await click("Cancel");
    expect(server.writes).toEqual([]);
    expect(await text()).not.toContain("Stadtwerke");

    await click("Add sender, date and amount");
    await type("Sender", "Stadtwerke Süd");
    await type("Amount", "");
    // What the person wrote is theirs.
    expect(await hint("Sender")).toBe("");
    expect(await hint("Amount")).toBe("");
    expect(await hint("Date on it")).toBe("Suggested");
    await click("Save");
    await waitFor(async () => {
      expect(await text()).toContain("Saved.");
    });
    expect(server.writes.map(({ body }) => body)).toEqual([
      {
        supplier: "Stadtwerke Süd",
        document_date: "2026-11-03",
        amount_minor: null,
        currency: null,
      },
    ]);
  });

  it("a_saved_value_is_never_replaced", async () => {
    await details({
      paperwork: { ...empty, supplier: "Waterworks" },
      suggested,
    });
    await click("Edit");
    expect((await field("Sender")).value).toBe("Waterworks");
    expect((await field("Date on it")).value).toBe("");
    expect((await field("Amount")).value).toBe("");
    expect(await text()).not.toContain("Suggested");
  });

  it("a letter that is only marked as paperwork gets them", async () => {
    await details({
      paperwork: empty,
      suggested: { ...empty, supplier: "Stadtwerke" },
    });
    await click("Add sender, date and amount");
    expect((await field("Sender")).value).toBe("Stadtwerke");
    expect(await hint("Sender")).toBe("Suggested");
    expect(await hint("Date on it")).toBe("");
    expect(await hint("Amount")).toBe("");
  });

  it("an amount that could be read in two ways says how it was read", async () => {
    await details({
      suggested: { ...empty, amount_minor: 1234, currency: "KWD" },
    });
    await click("Add sender, date and amount");
    expect(await hint("Amount")).toMatch(/^Suggested\. This is KWD\s1\.234\.$/);
  });

  it("the_form_works_without_suggestions", async () => {
    const server = await details();
    await click("Add sender, date and amount");
    expect(await text()).not.toContain("Suggested");
    await type("Sender", "Stadtwerke");
    await click("Save");
    await waitFor(() => {
      expect(server.writes).toHaveLength(1);
    });
  });
});
