import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type FileNode, pathId } from "../src/api.ts";
import {
  type LetterBlock,
  csvOf,
  letterOf,
  workbookOf,
} from "../src/document-text.ts";
import { mount } from "./mount.ts";
import { axeViolations } from "./axe.ts";
import {
  SPACES,
  fileId,
  filesContext,
  node,
  nodePath,
  problem,
} from "./fixtures.ts";

const LETTER = node(fileId(81), "Letter.docx", {
  media_type:
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
});
const TEXT = `GET /api/files/v1/files/${pathId(LETTER.id)}/text`;
const DOWNLOAD = "Download it to open it.";
const VALUES = "Values only. Download the file for its formulas and charts.";
const TEXT_ONLY = "Text only. Download the file for its layout and pictures.";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(answer: () => Response, { file = LETTER, guest = false } = {}) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${file.id}`,
    api: { ...SPACES, [nodePath(file.id)]: file, [TEXT]: answer },
    ...(guest
      ? {
          session: { kind: "link" as const },
          intent: {
            kind: "open" as const,
            objects: [{ id: file.id, type: "files/file" }],
          },
        }
      : {}),
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const says = (el: HTMLElement, words: string) =>
  waitFor(() => {
    expect(el.textContent).toContain(words);
  });
const text =
  (blocks: LetterBlock[], truncated = false) =>
  () =>
    Response.json({ blocks, truncated });
const all = (el: Element, selector: string): string[] =>
  [...el.querySelectorAll(selector)].map((e) => e.textContent.trim());

describe("A letter on the web", () => {
  it("a_letter_is_read_in_order", async () => {
    const { el } = open(
      text([
        { kind: "heading", level: 1, text: "School trip" },
        { kind: "paragraph", text: "Dear parents,\nwe go to the forest." },
        { kind: "item", level: 1, text: "Boots" },
        { kind: "item", level: 2, text: "Waterproof" },
        { kind: "item", level: 1, text: "Lunch" },
        {
          kind: "table",
          rows: [
            ["Monday", "8:00"],
            ["Friday", "9:00"],
          ],
        },
        { kind: "heading", level: 2, text: "Contact" },
      ]),
    );
    await says(el, TEXT_ONLY);
    const letter = el.querySelector("article");
    if (!letter) throw new Error("no letter");
    expect([...letter.children].map((e) => e.localName)).toEqual([
      "h2",
      "p",
      "ul",
      "table",
      "h3",
    ]);
    expect(all(letter, ":scope > p")).toEqual([
      "Dear parents,\nwe go to the forest.",
    ]);
    expect(all(letter, "ul ul > li")).toEqual(["Waterproof"]);
    expect(all(letter, ":scope > ul > li > p")).toEqual(["Boots", "Lunch"]);
    // Whether the first row names the columns is not known.
    expect(all(letter, "th")).toEqual([]);
    expect(all(letter, "td")).toEqual(["Monday", "8:00", "Friday", "9:00"]);
    expect(el.textContent).not.toContain("goes on");
    expect(el.querySelector("button.download")).not.toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("markup_and_addresses_in_a_letter_are_text", async () => {
    const words = [
      '<script>window.pwned=1</script><img src="https://evil.example/a.png" onerror=window.pwned=1>',
      "https://evil.example/login",
      "[Sign in](https://evil.example) javascript:window.pwned=1",
      "![](https://evil.example/b.png)",
    ];
    const { el } = open(
      text([
        ...words.map((text) => ({ kind: "paragraph", text }) as const),
        { kind: "heading", level: 1, text: words[0] ?? "" },
        { kind: "item", level: 1, text: words[0] ?? "" },
        { kind: "table", rows: [words] },
      ]),
    );
    await says(el, TEXT_ONLY);
    const letter = el.querySelector("article");
    expect(all(letter ?? el, ":scope > p")).toEqual(words);
    expect(all(letter ?? el, "td")).toEqual(words);
    expect(
      letter?.querySelector("a, img, script, [href], [src], [style]"),
    ).toBeNull();
    expect(Reflect.get(window, "pwned")).toBeUndefined();
  });

  it("a_long_letter_says_it_was_cut", async () => {
    const { el } = open(text([{ kind: "paragraph", text: "Chapter 1" }], true));
    await says(el, "you see its beginning");
    // Where the text stops, too.
    expect(el.textContent.indexOf("The document goes on here")).toBeGreaterThan(
      el.textContent.indexOf("Chapter 1"),
    );
    expect(await axeViolations(el)).toEqual([]);
  });

  it("a_letter_with_too_many_parts_is_cut", () => {
    const row = Array.from({ length: 300_000 }, () => "");
    const start = { kind: "paragraph", text: "Dear" } as const;
    const { parts, cut } = letterOf(
      [start, { kind: "table", rows: [row] }],
      false,
    );
    expect(parts).toHaveLength(1);
    expect(cut).toBe(true);
  });

  it("a_deep_heading_stays_a_heading", () => {
    const { parts } = letterOf(
      [{ kind: "heading", level: 9, text: "Deep" }],
      false,
    );
    expect(parts.map((part) => part.is)).toEqual(["h6"]);
  });

  it("a_list_may_start_deep_and_come_back", () => {
    const item = (level: number, text: string) =>
      ({ kind: "item", level, text }) as const;
    const { parts } = letterOf(
      [item(3, "a"), item(3, "b"), item(1, "c"), item(3, "d"), item(2, "e")],
      false,
    );
    const outline = (list: typeof parts): unknown =>
      list.flatMap((part): unknown[] =>
        part.is === "text"
          ? [part.text]
          : part.is === "ul"
            ? [outline(part.parts)]
            : "parts" in part
              ? (outline(part.parts) as unknown[])
              : [],
      );
    expect(outline(parts)).toEqual([
      ["a", "b"],
      ["c", ["d"], ["e"]],
    ]);
  });

  it.each([
    [404, "urn:stube:problem:files:no-text"],
    [507, "urn:stube:problem:insufficient-storage"],
  ])("no_text_offers_the_download (%i)", async (status, type) => {
    const { el } = open(() => problem(status, type));
    await says(el, DOWNLOAD);
    expect(el.querySelector("article")).toBeNull();
    expect(el.querySelector("button.download")).not.toBeNull();
  });

  it("a letter without words offers the download", async () => {
    const { el } = open(text([]));
    await says(el, DOWNLOAD);
  });

  it("without_access_nothing_is_shown", async () => {
    const { el } = open(() =>
      problem(404, "urn:stube:problem:not-found", "Not found here"),
    );
    await says(el, "Not found here");
    expect(el.querySelector("article, button.download")).toBeNull();
    expect(el.textContent).not.toContain(LETTER.name);
  });

  it("a_letter_waits_its_turn", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    cleanup.push(() => vi.useRealTimers());
    const answers = [
      () =>
        new Response('{"waiting":true}', {
          status: 202,
          headers: { "retry-after": "3" },
        }),
      text([{ kind: "paragraph", text: "Dear" }]),
    ];
    const asked = vi.fn(() => answers.shift()?.() ?? new Response());
    const { el } = open(asked);
    await vi.waitFor(() => {
      expect(el.querySelector("[role=status]")?.textContent).toContain(
        "Reading the text",
      );
    });
    expect(el.querySelector("button.download")).not.toBeNull();
    await vi.waitFor(() => {
      expect(asked).toHaveBeenCalledOnce();
    });
    await vi.advanceTimersByTimeAsync(3100);
    await vi.waitFor(() => {
      expect(el.querySelector("article")?.textContent).toContain("Dear");
    });
    expect(asked).toHaveBeenCalledTimes(2);
  });

  it.each([
    ["Letter.ODT", "application/octet-stream", true],
    ["letter", "application/vnd.oasis.opendocument.text", true],
    [
      "Budget.xlsx",
      "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      false,
    ],
    ["Trip.PPTX", "application/octet-stream", true],
    ["trip", "application/vnd.oasis.opendocument.presentation", true],
    ["Slides.ppt", "application/vnd.ms-powerpoint", false],
    ["Letter.doc", "application/msword", false],
  ])("%s of type %s is read: %s", async (name, media_type, read) => {
    const file: FileNode = { ...LETTER, name, media_type };
    const { el } = open(text([{ kind: "paragraph", text: "Dear" }]), { file });
    await says(
      el,
      read ? TEXT_ONLY : name.endsWith("xlsx") ? VALUES : DOWNLOAD,
    );
  });

  it("a_guest_downloads_a_letter", async () => {
    const { el, ctx } = open(text([{ kind: "paragraph", text: "Dear" }]), {
      guest: true,
    });
    await says(el, DOWNLOAD);
    expect(ctx.calls.api).not.toContain(TEXT);
  });
});

const BUDGET = node(LETTER.id, "Budget.xlsx", {
  media_type:
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
});
const HARMFUL =
  '<img src="https://evil.example/a.png" onerror=window.pwned=1><script>window.pwned=1</script>';
const table = (el: Element, name: string): Element => {
  const found = el.querySelector(`section[aria-label="${name}"] table`);
  if (!found) throw new Error(`no table ${name}`);
  return found;
};
const heads = (el: Element) => all(el, "thead th");
/** The rows as a wide page shows them. */
const rows = (el: Element) =>
  [...el.querySelectorAll("tbody > tr:not(.detail, .sentinel)")].map((row) =>
    all(row, "td"),
  );

describe("A table on the web", () => {
  it("a_spreadsheet_shows_its_sheets", async () => {
    const { el } = open(
      text([
        { kind: "heading", level: 1, text: "Household" },
        {
          kind: "table",
          rows: [["Item", "Cost"], ["Rent", "950"], ["Power"]],
        },
        { kind: "heading", level: 1, text: "Garden" },
        {
          kind: "table",
          rows: [
            ["", "Plan 2027"],
            ["Seeds", "", "12.5"],
          ],
        },
        { kind: "heading", level: 1, text: "Later" },
      ]),
      { file: BUDGET },
    );
    await says(el, VALUES);
    await waitFor(() => table(el, "Garden"));
    expect(heads(table(el, "Household"))).toEqual(["Item", "Cost"]);
    expect(rows(table(el, "Household"))).toEqual([
      ["Rent", "950"],
      ["Power", ""],
    ]);
    // A first row that does not name every column is a row.
    expect(heads(table(el, "Garden"))).toEqual(["A", "B", "C"]);
    expect(rows(table(el, "Garden"))).toEqual([
      ["", "Plan 2027", ""],
      ["Seeds", "", "12.5"],
    ]);
    expect(el.textContent).toContain("Later");
    expect(el.textContent).toContain("This sheet is empty.");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("a_cell_with_markup_is_text", async () => {
    const { el } = open(
      text([
        { kind: "heading", level: 1, text: HARMFUL },
        {
          kind: "table",
          rows: [
            [HARMFUL, "https://evil.example/login"],
            [HARMFUL, '=HYPERLINK("https://evil.example")'],
          ],
        },
      ]),
      { file: BUDGET },
    );
    await says(el, VALUES);
    const found = await waitFor(() => {
      const found = el.querySelector("table");
      if (!found) throw new Error("no table");
      return found;
    });
    expect(found.querySelector("caption")?.textContent).toBe(HARMFUL);
    expect(heads(found)[0]).toBe(HARMFUL);
    expect(rows(found)).toEqual([
      [HARMFUL, '=HYPERLINK("https://evil.example")'],
    ]);
    expect(
      el.querySelector("table :is(a, img, script, [href], [src], [style])"),
    ).toBeNull();
    expect(Reflect.get(window, "pwned")).toBeUndefined();
  });

  it("a_long_sheet_shows_its_first_rows_and_says_so", () => {
    const line = Array.from({ length: 10 }, (_, at) => String(at));
    const long = Array.from({ length: 50_000 }, () => line);
    const { sheets, cut } = workbookOf(
      [
        { kind: "heading", level: 1, text: "A" },
        { kind: "table", rows: long },
        { kind: "heading", level: 1, text: "B" },
      ],
      false,
    );
    expect(cut).toBe(true);
    expect(sheets).toHaveLength(1);
    expect(sheets?.[0]?.rows.length).toBeGreaterThan(100);
    expect(sheets?.[0]?.rows.length).toBeLessThan(2_001);
    // Every row is as wide as the widest, so one far cell counts for all.
    const far = [Array.from({ length: 16_384 }, () => "x"), ["y"], ["z"]];
    expect(workbookOf([{ kind: "table", rows: far }], false).cut).toBe(true);
  });

  it("a_cut_sheet_is_not_called_empty", () => {
    const { sheets } = workbookOf(
      [{ kind: "heading", level: 1, text: "A" }],
      true,
    );
    expect(sheets).toEqual([]);
  });
});

describe("A CSV file on the web", () => {
  const csv = (
    source: string | Uint8Array<ArrayBuffer>,
    name = "budget.csv",
    media_type = "application/vnd.ms-excel",
  ) => {
    const file = node(LETTER.id, name, { media_type });
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/file/${file.id}`,
      api: {
        ...SPACES,
        [nodePath(file.id)]: file,
        [`GET /api/files/v1/files/${pathId(file.id)}/content?disposition=inline`]:
          () => new Response(source),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    return el;
  };
  const cells = (source: string, name = "a.csv") => {
    const sheet = csvOf(source, name)?.sheets?.[0];
    return (
      sheet && [
        sheet.columns.map(({ header }) => header),
        ...sheet.rows.map(({ cells }) => cells),
      ]
    );
  };

  it("a_csv_with_quotes_and_semicolons_is_a_table", async () => {
    const el = csv(
      '\uFEFFItem;Note;Cost\r\n"Rent; warm";"He said ""yes""\nand signed";950,00\r\nPower;;84,20\r\n',
    );
    const found = await waitFor(() => table(el, "budget.csv"));
    expect(heads(found)).toEqual(["Item", "Note", "Cost"]);
    expect(rows(found)).toEqual([
      ["Rent; warm", 'He said "yes"\nand signed', "950,00"],
      ["Power", "", "84,20"],
    ]);
    expect(found.querySelectorAll("tbody td.align-end")).toHaveLength(2);
    expect(await axeViolations(el)).toEqual([]);

    const source = [...el.querySelectorAll("button")].find(
      (button) => button.textContent.trim() === "Source",
    );
    source?.click();
    await waitFor(() => {
      expect(el.querySelector("pre")?.textContent).toContain('"Rent; warm"');
    });
    expect(source?.textContent.trim()).toBe("Table");
  });

  it.each([
    ["Windows-1252", [], (code: number) => [code]],
    ["UTF-16", [0xff, 0xfe], (code: number) => [code & 0xff, code >> 8]],
    [
      "big-endian UTF-16",
      [0xfe, 0xff],
      (code: number) => [code >> 8, code & 0xff],
    ],
  ])("umlauts_are_right_in_a_csv_in_%s", async (_, mark, write) => {
    const source = "Name;Straße\nMüller;Bäckerweg 3\n";
    const codes = Array.from({ length: source.length }, (_, at) =>
      source.charCodeAt(at),
    );
    const bytes = codes.flatMap((code) => write(code));
    const el = csv(Uint8Array.from([...mark, ...bytes]));
    const found = await waitFor(() => table(el, "budget.csv"));
    expect(heads(found)).toEqual(["Name", "Straße"]);
    expect(rows(found)).toEqual([["Müller", "Bäckerweg 3"]]);
  });

  it("the sign between the values is found", () => {
    const rows = [
      ["Item", "Note"],
      ["Rent", "a, b"],
      ["Power", "c, d"],
    ];
    const joined = (sign: string) =>
      rows.map((row) => row.join(sign)).join("\n");
    expect(cells(joined(";"))).toEqual(rows);
    expect(cells(joined("\t"), "a.tsv")).toEqual(rows);
    expect(cells("Item,Note\nRent,a; b\nPower,c")).toEqual([
      ["Item", "Note"],
      ["Rent", "a; b"],
      ["Power", "c"],
    ]);
    // Some programs name it in the first line.
    expect(cells("sep=|\r\nItem|Note\r\nRent|a;b")).toEqual([
      ["Item", "Note"],
      ["Rent", "a;b"],
    ]);
  });

  it.each([
    ["one column", "Dear diary\ntoday it rained\n"],
    ["a quote that never ends", 'Item;Cost\n"Rent;950\nPower;84\n'],
    ["words after a quote", 'Item;Cost\n"Rent" x;950\n'],
    ["no table", "a;b\nsome words\nmore words\nand more\nand more\n"],
    ["nothing", ""],
  ])("a_csv_that_cannot_be_read_shows_its_source: %s", async (_, source) => {
    const el = csv(source);
    await waitFor(() => {
      expect(el.querySelector("pre")?.textContent).toBe(source);
    });
    expect(el.querySelector("table")).toBeNull();
    expect(el.textContent).not.toContain("Source");
  });

  it("markup_in_a_csv_is_text", async () => {
    const el = csv(`Name;Note\n${HARMFUL};https://evil.example\n`);
    const found = await waitFor(() => table(el, "budget.csv"));
    expect(rows(found)).toEqual([[HARMFUL, "https://evil.example"]]);
    expect(found.querySelector("a, img, script")).toBeNull();
    expect(Reflect.get(window, "pwned")).toBeUndefined();
  });
});
