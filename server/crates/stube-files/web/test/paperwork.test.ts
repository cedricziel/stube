import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { removePaperwork, savePaperwork } from "../src/paperwork.ts";
import { axeViolations } from "./axe.ts";
import { HOME, SPACES, fileId, filesContext, folder, folderId, node, problem } from "./fixtures.ts";

interface Values {
  supplier: string | null;
  document_date: string | null;
  amount_minor: number | null;
  currency: string | null;
}
const none: Values = { supplier: null, document_date: null, amount_minor: null, currency: null };
const BILLS = folderId(70);

/** The table is at its end; `reachEnd` scrolls there. */
let reachEnd = (): void => undefined;
let cleanup: (() => unknown) | undefined;
let saved: { name: string; blob: Blob } | undefined;
beforeEach(() => {
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(seen: (entries: { isIntersecting: boolean }[]) => void) {
        reachEnd = () => {
          seen([{ isIntersecting: true }]);
        };
      }
      observe = (): void => undefined;
      disconnect(): void {
        reachEnd = () => undefined;
      }
    },
  );
  saved = undefined;
  let blob = new Blob();
  vi.spyOn(URL, "createObjectURL").mockImplementation((made) => {
    blob = made as Blob;
    return "blob:list";
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    saved = { name: this.download, blob };
  });
});
afterEach(async () => {
  await cleanup?.();
  cleanup = undefined;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

/** Counts over all tests: the page remembers the files that it wrote values for. */
let made = 0;

/** A server whose search names files, maybe late, and whose `stat` knows what they hold. */
function paperworkServer(pageSize = 100) {
  const files = new Map<string, { name: string; parent: string; values: Values | null; words: string }>();
  const server = {
    pageSize,
    /** What the search has not learned yet. */
    unknown: new Set<string>(),
    searches: [] as URLSearchParams[],
    refuse: undefined as ((query: URLSearchParams) => Response | undefined) | undefined,
    /** The requests that wait until `release`, or until the page gives them up. */
    holds: undefined as ((url: string) => boolean) | undefined,
    waiting: 0,
    release: (): void => undefined,
    held(signal?: AbortSignal | null): Promise<void> {
      server.waiting++;
      return new Promise((resolve, reject) => {
        server.release = resolve;
        signal?.addEventListener("abort", () => {
          reject(new DOMException("Aborted", "AbortError"));
        });
      });
    },
    files,
    add(name: string, values: Partial<Values>, { parent = BILLS, words = "" } = {}): string {
      const id = fileId(800 + made++);
      files.set(id, { name, parent, values: { ...none, ...values }, words });
      return id;
    },
    fetch(url: string, init?: RequestInit): Response | undefined {
      const { pathname, searchParams: query } = new URL(url, "http://stube.test");
      if (pathname === "/api/v1/search") {
        server.searches.push(query);
        if (server.refuse) {
          const refused = server.refuse(query);
          if (refused) return refused;
        }
        const all = [...files].filter(([id, { values }]) => values && !server.unknown.has(id));
        if (query.has("facets")) {
          const years = new Set(all.flatMap(([, { values }]) => values?.document_date?.slice(0, 4) ?? []));
          const values = [...years].map((value) => ({ value, count: 1 }));
          return Response.json({ items: [], facets: [{ key: "paperwork_year", values }], facets_exact: true });
        }
        const year = query.get("facet.paperwork_year");
        const words = query.get("query");
        const hits = all.filter(
          ([, { name, values, words: text }]) =>
            (!year || values?.document_date?.startsWith(year)) &&
            (!words || `${name} ${values?.supplier ?? ""} ${text}`.toLowerCase().includes(words.toLowerCase())),
        );
        const from = Number(query.get("cursor") ?? 0);
        const to = from + server.pageSize;
        return Response.json({
          items: hits.slice(from, to).map(([id, { name }]) => ({ id, type: "files/file", title: name })),
          facets: [],
          facets_exact: true,
          next_cursor: to < hits.length ? String(to) : null,
        });
      }
      if (pathname === "/api/files/v1/nodes/stat") {
        const { ids } = JSON.parse(init?.body as string) as { ids: string[] };
        const items = ids.flatMap((id) => {
          const file = files.get(id);
          return file ? [{ ...node(id, file.name), parent: file.parent, paperwork: file.values ?? undefined }] : [];
        });
        return Response.json({ items, not_found: ids.filter((id) => !files.has(id)) });
      }
      const [, uuid, last] = /\/nodes\/([^/]+)\/(path|paperwork)$/.exec(pathname) ?? [];
      const id = [...files.keys()].find((each) => each.endsWith(uuid ?? "-"));
      const file = id ? files.get(id) : undefined;
      if (last === "path" && id && file)
        return Response.json({
          items: [node(HOME, ""), ...(file.parent === HOME ? [] : [node(file.parent, "Bills")]), node(id, file.name)],
        });
      if (last === "paperwork" && file) {
        file.values = init?.method === "PUT" ? (JSON.parse(init.body as string) as Values) : null;
        return init?.method === "PUT"
          ? Response.json({ paperwork: file.values, etag: '"2"', can_edit: true })
          : new Response(null, { status: 204 });
      }
      return undefined;
    },
  };
  return server;
}
type Server = ReturnType<typeof paperworkServer>;

function open(server: Server, route = "/paperwork") {
  const ctx = filesContext({
    route,
    api: { ...SPACES, ...folder(node(HOME, ""), []), ...folder(node(BILLS, "Bills", { parent: HOME }), []) },
  });
  const fetch = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = async (url, init) => {
    if (server.holds?.(url)) await server.held(init?.signal);
    return server.fetch(url, init) ?? (await fetch(url, init));
  };
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(el, ctx);
  cleanup = () => handle.unmount();
  return ctx;
}

const page = () => within(document.body);
/** The cells of each row that a wide window shows. */
const rows = (): string[][] =>
  [...document.querySelectorAll("tbody tr:not(.detail, .sentinel)")]
    .map((row) => [...row.querySelectorAll("td[data-priority]")].map((cell) => cell.textContent.trim()))
    .filter((cells) => cells.length > 0);
const names = (): (string | undefined)[] => rows().map(([name]) => name);
async function shows(...expected: string[]): Promise<void> {
  await waitFor(() => {
    expect(names()).toEqual(expected);
  });
}
async function choose(year: string): Promise<void> {
  fireEvent.click(page().getByRole("combobox", { name: "Year" }));
  fireEvent.click(await page().findByRole("option", { name: year }));
}
async function download(): Promise<string[]> {
  fireEvent.click(page().getByRole("button", { name: "Download list" }));
  return await savedLines();
}
async function savedLines(): Promise<string[]> {
  await waitFor(() => {
    expect(saved).toBeDefined();
  });
  const bytes = new Uint8Array((await saved?.blob.arrayBuffer()) ?? new ArrayBuffer(0));
  return new TextDecoder("utf-8", { ignoreBOM: true }).decode(bytes).split("\r\n");
}

it("lists_supplier_date_and_amount", async () => {
  const server = paperworkServer();
  server.add("Power.pdf", { supplier: "Stadtwerke", document_date: "2026-11-03", amount_minor: 8420, currency: "EUR" });
  server.add("School.pdf", {});
  const ctx = open(server);
  await shows("Power.pdf", "School.pdf");
  expect(rows()).toEqual([
    ["Power.pdf", "Stadtwerke", "Nov 3, 2026", "€84.20"],
    ["School.pdf", "", "", ""],
  ]);
  expect(page().getByRole("button", { name: "Paperwork" }).getAttribute("aria-current")).toBe("page");
  expect(page().queryByRole("button", { name: "Show as grid" })).toBeNull();
  expect(await axeViolations(document.body)).toEqual([]);

  fireEvent.click(page().getByRole("button", { name: "Show Power.pdf in its folder" }));
  await waitFor(() => {
    expect(ctx.route.path).toBe(`/folder/${BILLS}`);
  });
});

it("the_year_and_the_words_narrow_it", async () => {
  const server = paperworkServer();
  server.add("Old.pdf", { document_date: "2025-01-01" });
  server.add("Early.pdf", { supplier: "Waterworks", document_date: "2026-01-05" });
  server.add("Late.pdf", { supplier: "Stadtwerke", document_date: "2026-11-03" });
  server.add("Undated.pdf", {});
  const ctx = open(server);
  await shows("Old.pdf", "Early.pdf", "Late.pdf", "Undated.pdf");

  // A whole year is sorted by the date on the letters.
  await choose("2026");
  await shows("Late.pdf", "Early.pdf");
  expect(ctx.route.query.get("year")).toBe("2026");
  fireEvent.click(page().getByRole("button", { name: "Sender" }));
  await shows("Late.pdf", "Early.pdf");
  fireEvent.click(page().getByRole("button", { name: "Sender" }));
  await shows("Early.pdf", "Late.pdf");

  fireEvent.input(page().getByLabelText("Search paperwork"), { target: { value: "stadt" } });
  await shows("Late.pdf");
  expect(ctx.route.query.get("q")).toBe("stadt");
  await choose("2025");
  await page().findByText("Nothing found");
  await choose("All years");
  await shows("Late.pdf");
});

it("the address opens with its year and words", async () => {
  const server = paperworkServer();
  server.add("Early.pdf", { supplier: "Waterworks", document_date: "2026-01-05" });
  server.add("Late.pdf", { supplier: "Stadtwerke", document_date: "2026-11-03" });
  open(server, "/paperwork?year=2026&q=water");
  await shows("Early.pdf");
  expect(page().getByLabelText<HTMLInputElement>("Search paperwork").value).toBe("water");
});

it("a_letter_just_added_is_first_at_once", async () => {
  const server = paperworkServer();
  const old = server.add("Old.pdf", { document_date: "2026-01-05" });
  const fresh = server.add("New.pdf", {});
  const file = server.files.get(fresh);
  if (file) file.values = null;
  server.unknown.add(fresh);
  const ctx = open(server);
  await shows("Old.pdf");
  await savePaperwork(ctx.api, fresh, '"1"', { ...none, supplier: "Stadtwerke", document_date: "2025-05-05" });
  await shows("New.pdf", "Old.pdf");
  // Only where it belongs.
  await choose("2026");
  await shows("Old.pdf");
  await choose("All years");
  fireEvent.input(page().getByLabelText("Search paperwork"), { target: { value: "stadtwerke new" } });
  await shows("New.pdf");
  fireEvent.input(page().getByLabelText("Search paperwork"), { target: { value: "" } });
  await shows("New.pdf", "Old.pdf");
  // The search still names it; the file itself says otherwise.
  const fetch = server.fetch.bind(server);
  server.fetch = (url, init) => {
    const answer = fetch(url, init);
    if (init?.method === "DELETE") server.unknown.delete(old);
    return answer;
  };
  await removePaperwork(ctx.api, old);
  await shows("New.pdf");
});

it("a file that left paperwork is not listed though the search names it", async () => {
  const server = paperworkServer();
  server.add("Here.pdf", { document_date: "2026-01-05" });
  const moved = server.add("Moved.pdf", { document_date: "2026-01-05" });
  const fetch = server.fetch.bind(server);
  server.fetch = (url, init) => {
    // It gets another date between the two answers.
    const answer = fetch(url, init);
    const file = server.files.get(moved);
    if (url.startsWith("/api/v1/search") && file) file.values = { ...none, document_date: "2024-01-05" };
    return answer;
  };
  open(server, "/paperwork?year=2026");
  await shows("Here.pdf");
});

it("a file in the trash is not listed though the search names it", async () => {
  const server = paperworkServer();
  server.add("Here.pdf", {});
  const trashed = server.add("Trashed.pdf", {});
  const fetch = server.fetch.bind(server);
  server.fetch = (url, init) => {
    const answer = fetch(url, init);
    // `stat` answers a trashed file like one that is gone.
    if (url.startsWith("/api/v1/search")) server.files.delete(trashed);
    return answer;
  };
  open(server);
  await shows("Here.pdf");
});

it.each([
  ["the server failed", () => problem(500, "urn:stube:problem:internal")],
  ["the connection was lost", () => {
    throw new TypeError("Connection lost");
  }],
])("a_failed_list_can_be_retried after %s", async (_, answer) => {
  const server = paperworkServer();
  server.add("Power.pdf", {});
  server.refuse = answer;
  open(server);
  const retry = await page().findByRole("button", { name: "Try again" });
  expect(await axeViolations(document.body)).toEqual([]);
  server.refuse = undefined;
  fireEvent.click(retry);
  await shows("Power.pdf");
});

it("an empty list says how it fills", async () => {
  open(paperworkServer());
  await page().findByText("No paperwork yet");
  expect(page().getByRole<HTMLButtonElement>("button", { name: "Download list" }).disabled).toBe(true);
});

const pageFails = (query: URLSearchParams): Response | undefined =>
  query.has("cursor") ? problem(500, "urn:stube:problem:internal") : undefined;

describe("more than one page", () => {
  it("reads on at the end, and again after a failure", async () => {
    const server = paperworkServer(2);
    for (const name of ["1", "2", "3", "4", "5"]) server.add(name, {});
    open(server);
    await shows("1", "2");
    // Sorting now would sort a part only.
    expect(page().queryByRole("button", { name: "Amount" })).toBeNull();
    reachEnd();
    await shows("1", "2", "3", "4");
    server.refuse = pageFails;
    reachEnd();
    const retry = await page().findByRole("button", { name: "Try again" });
    server.refuse = undefined;
    fireEvent.click(retry);
    await shows("1", "2", "3", "4", "5");
    expect(page().getByRole("button", { name: "Amount" })).toBeTruthy();
  });

  it("another_filter_while_the_next_page_loads_is_no_failure", async () => {
    const server = paperworkServer(2);
    for (const name of ["Bill 1", "Bill 2", "Bill 3", "Water"]) server.add(name, {});
    open(server);
    await shows("Bill 1", "Bill 2");
    server.holds = (url) => url.startsWith("/api/v1/search") && !url.includes("facets=");
    reachEnd();
    await waitFor(() => {
      expect(server.waiting).toBe(1);
    });
    fireEvent.input(page().getByLabelText("Search paperwork"), { target: { value: "water" } });
    await waitFor(() => {
      expect(server.waiting).toBe(2);
    });
    expect(page().queryByText("The rest could not be loaded.")).toBeNull();
    expect(document.querySelector('table [aria-busy="true"]')).not.toBeNull();
    server.holds = undefined;
    server.release();
    await shows("Water");
    expect(document.querySelector('table [aria-busy="true"]')).toBeNull();
  });

  it("a year is read whole, so that it can be sorted", async () => {
    const server = paperworkServer(2);
    for (const month of ["03", "01", "05", "02"]) server.add(month, { document_date: `2026-${month}-01` });
    open(server, "/paperwork?year=2026");
    await shows("05", "03", "02", "01");
  });

  it("words_say_that_only_the_best_are_here", async () => {
    const server = paperworkServer(2);
    for (const name of ["Bill 1", "Bill 2", "Bill 149"]) server.add(name, {});
    open(server, "/paperwork?q=bill");
    await page().findByText(/only the 200 best matches/);
    fireEvent.input(page().getByLabelText("Search paperwork"), { target: { value: "bill 149" } });
    await shows("Bill 149");
    expect(page().queryByText(/only the 200 best matches/)).toBeNull();
  });
});

describe("Download list", () => {
  const LINK = (id: string): string => `/app/files/file/${id}`;

  it("the_table_holds_what_is_shown_on_every_page", async () => {
    const server = paperworkServer(2);
    const ids = [
      server.add("Power.pdf", {
        supplier: "Stadtwerke Süd",
        document_date: "2026-11-03",
        amount_minor: 8420,
        currency: "EUR",
      }),
      server.add('Say "hi", twice.pdf', {}, { parent: HOME }),
      server.add("Credit.pdf", { amount_minor: -1250, currency: "EUR" }),
      server.add("Yen.pdf", { amount_minor: 8420, currency: "JPY" }),
      server.add("Dinar.pdf", { amount_minor: 1, currency: "KWD" }),
    ];
    open(server);
    await shows("Power.pdf", 'Say "hi", twice.pdf');
    const [head, ...lines] = await download();
    expect(saved?.name).toBe("Paperwork.csv");
    expect(head).toBe('\uFEFF"Name","Folder","Sender","Date","Amount","Currency","Link"');
    expect(lines.pop()).toBe("");
    const cells = lines.map((line) => line.slice(1, -1).split('","'));
    expect(cells.map((row) => row.slice(0, -1))).toEqual([
      ["Power.pdf", "Home / Bills", "Stadtwerke Süd", "2026-11-03", "84.20", "EUR"],
      ['Say ""hi"", twice.pdf', "Home", "", "", "", ""],
      ["Credit.pdf", "Home / Bills", "", "", "-12.50", "EUR"],
      ["Yen.pdf", "Home / Bills", "", "", "8420", "JPY"],
      ["Dinar.pdf", "Home / Bills", "", "", "0.001", "KWD"],
    ]);
    ids.forEach((id, at) => {
      expect(cells[at]?.at(-1)?.endsWith(LINK(id))).toBe(true);
    });
  });

  it("holds the chosen year in the order on the screen", async () => {
    const server = paperworkServer(1);
    server.add("Early.pdf", { document_date: "2026-01-05" });
    server.add("Late.pdf", { document_date: "2026-11-03" });
    server.add("Old.pdf", { document_date: "2025-11-03" });
    open(server, "/paperwork?year=2026");
    await shows("Late.pdf", "Early.pdf");
    const lines = await download();
    expect(saved?.name).toBe("Paperwork 2026.csv");
    expect(lines.slice(1, -1).map((line) => line.split(",")[0])).toEqual(['"Late.pdf"', '"Early.pdf"']);
  });

  it("another_year_chosen_while_it_runs_changes_nothing_in_the_table", async () => {
    const server = paperworkServer();
    server.add("Early.pdf", { document_date: "2026-01-05" });
    server.add("Late.pdf", { document_date: "2026-11-03" });
    server.add("Old.pdf", { document_date: "2025-01-05" });
    server.add("Older.pdf", { document_date: "2025-11-03" });
    open(server, "/paperwork?year=2026");
    await shows("Late.pdf", "Early.pdf");
    fireEvent.click(page().getByRole("button", { name: "Date on it" }));
    await shows("Early.pdf", "Late.pdf");
    server.holds = (url) => url.startsWith("/api/v1/search");
    fireEvent.click(page().getByRole("button", { name: "Download list" }));
    await waitFor(() => {
      expect(server.waiting).toBe(1);
    });
    const { release } = server;
    server.holds = undefined;
    await choose("2025");
    await shows("Older.pdf", "Old.pdf");
    release();
    const lines = await savedLines();
    expect(saved?.name).toBe("Paperwork 2026.csv");
    expect(lines.slice(1, -1).map((line) => line.split(",")[0])).toEqual(['"Early.pdf"', '"Late.pdf"']);
  });

  it("waits until the chosen year is on the screen", async () => {
    const server = paperworkServer();
    server.add("New.pdf", { document_date: "2026-01-05" });
    server.add("Old.pdf", { document_date: "2025-01-05" });
    open(server);
    await shows("New.pdf", "Old.pdf");
    const button = page().getByRole<HTMLButtonElement>("button", { name: "Download list" });
    expect(button.disabled).toBe(false);
    server.holds = (url) => url.startsWith("/api/v1/search");
    await choose("2025");
    await waitFor(() => {
      expect(server.waiting).toBe(1);
    });
    expect(button.disabled).toBe(true);
    server.holds = undefined;
    server.release();
    await shows("Old.pdf");
    expect(button.disabled).toBe(false);
  });

  it("a_cell_that_looks_like_a_formula_is_text", async () => {
    const server = paperworkServer();
    const typed = ["=1+1", "+1", "-1", "@A1", " =1", "\t=1", "＝1"];
    for (const text of typed) server.add(text, { supplier: text, amount_minor: -100, currency: "EUR" });
    open(server);
    await waitFor(() => {
      expect(rows()).toHaveLength(typed.length);
    });
    const lines = (await download()).slice(1, -1);
    expect(lines).toHaveLength(typed.length);
    lines.forEach((line, at) => {
      const [name, , sender, , amount] = line.slice(1, -1).split('","');
      expect([name, sender]).toEqual([`'${typed[at] ?? ""}`, `'${typed[at] ?? ""}`]);
      expect(amount).toBe("-1.00");
    });
  });

  it("a page that fails leaves no half a file", async () => {
    const server = paperworkServer(1);
    server.add("1", {});
    server.add("2", {});
    const ctx = open(server);
    await shows("1");
    server.refuse = pageFails;
    fireEvent.click(page().getByRole("button", { name: "Download list" }));
    await waitFor(() => {
      expect(ctx.calls.toast.map(({ message }) => message)).toEqual([
        "The list could not be read to its end, so no file was saved. Try again.",
      ]);
    });
    expect(saved).toBeUndefined();
  });
});
