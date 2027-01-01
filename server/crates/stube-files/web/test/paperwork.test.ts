import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount as mountShown, unmount } from "svelte";
import { mount } from "./mount.ts";
import App from "../src/App.svelte";
import { texts as formal } from "../src/texts/de-formal.ts";
import { texts as du } from "../src/texts/de.ts";
import WithTexts from "./WithTexts.svelte";
import { removePaperwork, savePaperwork } from "../src/paperwork.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";

interface Values {
  supplier: string | null;
  document_date: string | null;
  amount_minor: number | null;
  currency: string | null;
}
const none: Values = {
  supplier: null,
  document_date: null,
  amount_minor: null,
  currency: null,
};
const isBare = (values: Values | null): boolean =>
  values !== null && Object.values(values).every((value) => value === null);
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
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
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
  const files = new Map<
    string,
    { name: string; parent: string; values: Values | null; words: string }
  >();
  const server = {
    pageSize,
    /** What the search has not learned yet. */
    unknown: new Set<string>(),
    searches: [] as URLSearchParams[],
    /** Letters that this person may not change. */
    readOnly: new Set<string>(),
    suggested: undefined as Values | undefined,
    refuse: undefined as
      ((query: URLSearchParams) => Response | undefined) | undefined,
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
    add(
      name: string,
      values: Partial<Values>,
      { parent = BILLS, words = "" } = {},
    ): string {
      const id = fileId(800 + made++);
      files.set(id, { name, parent, values: { ...none, ...values }, words });
      return id;
    },
    fetch(url: string, init?: RequestInit): Response | undefined {
      const { pathname, searchParams: query } = new URL(
        url,
        "http://stube.test",
      );
      if (pathname === "/api/v1/search") {
        server.searches.push(query);
        if (server.refuse) {
          const refused = server.refuse(query);
          if (refused) return refused;
        }
        const all = [...files].filter(
          ([id, { values }]) => values && !server.unknown.has(id),
        );
        if (query.has("facets")) {
          const years = new Set(
            all.flatMap(
              ([, { values }]) => values?.document_date?.slice(0, 4) ?? [],
            ),
          );
          const values = [...years].map((value) => ({ value, count: 1 }));
          const bare = all.filter(([, file]) => isBare(file.values)).length;
          const details = {
            key: "paperwork_details",
            values: bare > 0 ? [{ value: "none", count: bare }] : [],
          };
          return Response.json({
            items: [],
            facets: [{ key: "paperwork_year", values }, details],
            facets_exact: true,
          });
        }
        const year = query.get("facet.paperwork_year");
        const words = query.get("query");
        const hits = all.filter(
          ([, { name, values, words: text }]) =>
            (!year || values?.document_date?.startsWith(year)) &&
            (!query.has("facet.paperwork_details") || isBare(values)) &&
            (!words ||
              `${name} ${values?.supplier ?? ""} ${text}`
                .toLowerCase()
                .includes(words.toLowerCase())),
        );
        // As the real one, a cursor names a place and no number of files before it.
        const order = [...files.keys()];
        const after = order.indexOf(query.get("cursor") ?? "");
        const left = hits.filter(([id]) => order.indexOf(id) > after);
        const found = left.slice(0, server.pageSize);
        return Response.json({
          items: found.map(([id, { name }]) => ({
            id,
            type: "files/file",
            title: name,
          })),
          facets: [],
          facets_exact: true,
          next_cursor: left.length > found.length ? found.at(-1)?.[0] : null,
        });
      }
      if (pathname === "/api/files/v1/nodes/stat") {
        const { ids } = JSON.parse(init?.body as string) as { ids: string[] };
        const items = ids.flatMap((id) => {
          const file = files.get(id);
          return file
            ? [
                {
                  ...node(id, file.name),
                  parent: file.parent,
                  paperwork: file.values ?? undefined,
                },
              ]
            : [];
        });
        return Response.json({
          items,
          not_found: ids.filter((id) => !files.has(id)),
        });
      }
      const [, uuid, last] =
        /\/nodes\/([^/]+)\/(path|paperwork)$/.exec(pathname) ?? [];
      const id = [...files.keys()].find((each) => each.endsWith(uuid ?? "-"));
      const file = id ? files.get(id) : undefined;
      if (last === "path" && id && file)
        return Response.json({
          items: [
            node(HOME, ""),
            ...(file.parent === HOME ? [] : [node(file.parent, "Bills")]),
            node(id, file.name),
          ],
        });
      if (last === "paperwork" && file && (init?.method ?? "GET") === "GET")
        return Response.json({
          paperwork: file.values,
          etag: '"1"',
          can_edit: !server.readOnly.has(id ?? ""),
          suggested: server.suggested ?? null,
        });
      if (last === "paperwork" && file) {
        file.values =
          init?.method === "PUT"
            ? (JSON.parse(init.body as string) as Values)
            : null;
        return init?.method === "PUT"
          ? Response.json({
              paperwork: file.values,
              etag: '"2"',
              can_edit: true,
            })
          : new Response(null, { status: 204 });
      }
      return undefined;
    },
  };
  return server;
}
type Server = ReturnType<typeof paperworkServer>;

/** `german`: `true` with the texts for "Sie", `"du"` with "du". */
function open(
  server: Server,
  route = "/paperwork",
  german: boolean | "du" = false,
  hub: Partial<
    Pick<NonNullable<Parameters<typeof filesContext>[0]>, "save" | "saveText">
  > = {},
) {
  const locale = german === "du" ? "de" : german ? "de-x-formal" : null;
  const ctx = filesContext({
    route,
    ...(locale ? { session: { locale } } : {}),
    ...hub,
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), []),
      ...folder(node(BILLS, "Bills", { parent: HOME }), []),
    },
  });
  const fetch = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = async (url, init) => {
    if (server.holds?.(url)) await server.held(init?.signal);
    return server.fetch(url, init) ?? (await fetch(url, init));
  };
  const el = document.createElement("div");
  document.body.append(el);
  if (german) {
    const texts = german === "du" ? du : formal;
    const app = mountShown(WithTexts, {
      target: el,
      props: { texts, shows: App as never, given: { ctx } },
    });
    cleanup = () => unmount(app);
    return ctx;
  }
  const handle = mount(el, ctx);
  cleanup = () => handle.unmount();
  return ctx;
}

const page = () => within(document.body);
/** The cells of each row that a wide window shows. */
const rows = (): string[][] =>
  [...document.querySelectorAll("tbody tr:not(.detail, .sentinel)")]
    .map((row) =>
      [...row.querySelectorAll("td[data-priority]")].map((cell) =>
        cell.textContent.trim(),
      ),
    )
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
  const bytes = new Uint8Array(
    (await saved?.blob.arrayBuffer()) ?? new ArrayBuffer(0),
  );
  return new TextDecoder("utf-8", { ignoreBOM: true })
    .decode(bytes)
    .split("\r\n");
}

it("lists_supplier_date_and_amount", async () => {
  const server = paperworkServer();
  server.add("Power.pdf", {
    supplier: "Stadtwerke",
    document_date: "2026-11-03",
    amount_minor: 8420,
    currency: "EUR",
  });
  server.add("School.pdf", {});
  const ctx = open(server);
  await shows("Power.pdf", "School.pdf");
  expect(rows()).toEqual([
    ["Power.pdf", "Stadtwerke", "Nov 3, 2026", "€84.20"],
    ["School.pdf", "", "", ""],
  ]);
  expect(
    page()
      .getByRole("button", { name: "Paperwork" })
      .getAttribute("aria-current"),
  ).toBe("page");
  expect(page().queryByRole("button", { name: "Show as grid" })).toBeNull();
  expect(await axeViolations(document.body)).toEqual([]);

  fireEvent.click(
    page().getByRole("button", { name: "Show Power.pdf in its folder" }),
  );
  await waitFor(() => {
    expect(ctx.route.path).toBe(`/folder/${BILLS}`);
  });
});

it("the_year_and_the_words_narrow_it", async () => {
  const server = paperworkServer();
  server.add("Old.pdf", { document_date: "2025-01-01" });
  server.add("Early.pdf", {
    supplier: "Waterworks",
    document_date: "2026-01-05",
  });
  server.add("Late.pdf", {
    supplier: "Stadtwerke",
    document_date: "2026-11-03",
  });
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

  fireEvent.input(page().getByLabelText("Search paperwork"), {
    target: { value: "stadt" },
  });
  await shows("Late.pdf");
  expect(ctx.route.query.get("q")).toBe("stadt");
  await choose("2025");
  await page().findByText("Nothing found");
  await choose("All years");
  await shows("Late.pdf");
});

it("the address opens with its year and words", async () => {
  const server = paperworkServer();
  server.add("Early.pdf", {
    supplier: "Waterworks",
    document_date: "2026-01-05",
  });
  server.add("Late.pdf", {
    supplier: "Stadtwerke",
    document_date: "2026-11-03",
  });
  open(server, "/paperwork?year=2026&q=water");
  await shows("Early.pdf");
  expect(
    page().getByLabelText<HTMLInputElement>("Search paperwork").value,
  ).toBe("water");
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
  await savePaperwork(ctx.api, fresh, '"1"', {
    ...none,
    supplier: "Stadtwerke",
    document_date: "2025-05-05",
  });
  await shows("New.pdf", "Old.pdf");
  // Only where it belongs.
  await choose("2026");
  await shows("Old.pdf");
  await choose("All years");
  fireEvent.input(page().getByLabelText("Search paperwork"), {
    target: { value: "stadtwerke new" },
  });
  await shows("New.pdf");
  fireEvent.input(page().getByLabelText("Search paperwork"), {
    target: { value: "" },
  });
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
    if (url.startsWith("/api/v1/search") && file)
      file.values = { ...none, document_date: "2024-01-05" };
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
  [
    "the connection was lost",
    () => {
      throw new TypeError("Connection lost");
    },
  ],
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
  expect(
    page().getByRole<HTMLButtonElement>("button", { name: "Download list" })
      .disabled,
  ).toBe(true);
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
    for (const name of ["Bill 1", "Bill 2", "Bill 3", "Water"])
      server.add(name, {});
    open(server);
    await shows("Bill 1", "Bill 2");
    server.holds = (url) =>
      url.startsWith("/api/v1/search") && !url.includes("facets=");
    reachEnd();
    await waitFor(() => {
      expect(server.waiting).toBe(1);
    });
    fireEvent.input(page().getByLabelText("Search paperwork"), {
      target: { value: "water" },
    });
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
    for (const month of ["03", "01", "05", "02"])
      server.add(month, { document_date: `2026-${month}-01` });
    open(server, "/paperwork?year=2026");
    await shows("05", "03", "02", "01");
  });

  it("words_say_that_only_the_best_are_here", async () => {
    const server = paperworkServer(2);
    for (const name of ["Bill 1", "Bill 2", "Bill 149"]) server.add(name, {});
    open(server, "/paperwork?q=bill");
    await page().findByText(/only the 200 best matches/);
    fireEvent.input(page().getByLabelText("Search paperwork"), {
      target: { value: "bill 149" },
    });
    await shows("Bill 149");
    expect(page().queryByText(/only the 200 best matches/)).toBeNull();
  });
});

describe("letters without details", () => {
  const filter = () =>
    page().queryByRole<HTMLInputElement>("checkbox", {
      name: "Without details",
    });
  const dialog = async (name = "Add details") =>
    within(await page().findByRole("dialog", { name }));
  async function describeLetter(name: string) {
    fireEvent.click(
      await page().findByRole("button", { name: `Add details to ${name}` }),
    );
    const form = await dialog();
    await form.findByLabelText("Sender");
    return form;
  }
  const type = (
    form: Awaited<ReturnType<typeof dialog>>,
    text: string,
  ): void => {
    fireEvent.input(form.getByLabelText("Sender"), { target: { value: text } });
  };
  const press = (
    form: Awaited<ReturnType<typeof dialog>>,
    name: string,
  ): void => {
    fireEvent.click(form.getByRole("button", { name }));
  };
  const supplierOf = (server: Server, id: string) =>
    server.files.get(id)?.values?.supplier;

  it("the_filter_is_offered_only_when_a_letter_has_no_details", async () => {
    const server = paperworkServer();
    server.add("Power.pdf", {
      supplier: "Stadtwerke",
      document_date: "2026-11-03",
    });
    const first = open(server);
    await shows("Power.pdf");
    await waitFor(() => {
      expect(server.searches.some((query) => query.has("facets"))).toBe(true);
    });
    expect(filter()).toBeNull();
    expect(page().queryByRole("button", { name: /^Add details/ })).toBeNull();
    await cleanup?.();
    document.body.replaceChildren();
    expect(first.route.query.size).toBe(0);

    server.add("Scan.pdf", {});
    const ctx = open(server, "/paperwork?year=2026");
    await shows("Power.pdf");
    await waitFor(() => {
      expect(filter()).not.toBeNull();
    });
    fireEvent.click(page().getByRole("checkbox", { name: "Without details" }));
    // A letter without a date is in no year.
    await shows("Scan.pdf");
    expect(ctx.route.query.toString()).toBe("details=none");
    expect(await axeViolations(document.body)).toEqual([]);
    await choose("2026");
    await shows("Power.pdf");
    expect(filter()?.checked).toBe(false);
  });

  it("save_and_next_keeps_the_place", async () => {
    const server = paperworkServer(2);
    server.suggested = { ...none, supplier: "Waterworks" };
    const ids = ["1", "2", "3", "4", "5"].map((name) => server.add(name, {}));
    server.readOnly.add(ids[2] ?? "");
    open(server, "/paperwork?details=none");
    await shows("1", "2");
    const form = await describeLetter("2");
    expect(form.getByText("Suggested")).toBeTruthy();
    expect(await axeViolations(document.body)).toEqual([]);
    const read = server.searches.length;
    press(form, "Save and next");
    // The next page is read for it, and a letter that cannot be changed is passed over.
    await form.findByText("4");
    await form.findByText("Suggested");
    // Whoever hears the page is told, and stands in the first field.
    expect(form.getByRole("status").textContent).toBe("Saved. Next letter: 4");
    await waitFor(() => {
      expect(document.activeElement).toBe(form.getByLabelText("Sender"));
    });
    expect(supplierOf(server, ids[1] ?? "")).toBe("Waterworks");
    expect(
      server.searches.slice(read).every((query) => query.has("cursor")),
    ).toBe(true);
    type(form, "School");
    press(form, "Save");
    await waitFor(() => {
      expect(page().queryByRole("dialog")).toBeNull();
    });
    expect(supplierOf(server, ids[3] ?? "")).toBe("School");
    expect(names().slice(0, 2)).toEqual(["1", "3"]);
    await waitFor(() => {
      expect(document.activeElement?.getAttribute("aria-label")).toBe(
        "Add details to 5",
      );
    });
  });

  it("the_end_of_a_page_is_not_the_end_of_the_letters", async () => {
    const server = paperworkServer(1);
    server.add("1", {});
    server.add("2", {});
    open(server, "/paperwork?details=none");
    const form = await describeLetter("1");
    type(form, "School");
    press(form, "Save");
    await waitFor(() => {
      expect(page().queryByRole("dialog")).toBeNull();
    });
    expect(page().queryByText("All done")).toBeNull();
    reachEnd();
    await shows("2");
  });

  it("the_next_letter_waits_for_a_page_that_the_table_reads", async () => {
    const server = paperworkServer(1);
    server.add("1", {});
    server.add("2", {});
    open(server, "/paperwork?details=none");
    const form = await describeLetter("1");
    type(form, "School");
    server.holds = (url) => url.includes("cursor=");
    reachEnd();
    await waitFor(() => {
      expect(server.waiting).toBe(1);
    });
    press(form, "Save and next");
    await waitFor(() => {
      expect(form.queryByLabelText("Sender")).toBeNull();
    });
    server.release();
    await form.findByText("2");
    await form.findByLabelText("Sender");
    expect(server.waiting).toBe(1);
  });

  it("the_last_letter_ends_with_all_done", async () => {
    const server = paperworkServer();
    server.add("Power.pdf", { supplier: "Stadtwerke" });
    server.add("Scan.pdf", {});
    open(server, "/paperwork?details=none");
    const form = await describeLetter("Scan.pdf");
    expect(
      form.getByRole<HTMLButtonElement>("button", { name: "Save and next" })
        .disabled,
    ).toBe(true);
    type(form, "School");
    press(form, "Save and next");
    const end = await dialog("All done");
    expect(end.getByRole("status").textContent).toBe(
      "Saved. That was the last letter.",
    );
    await waitFor(() => {
      expect(document.activeElement).toBe(
        end.getByRole("button", { name: "Close" }),
      );
    });
    press(end, "Close");
    await page().findByText("Every letter has a sender, a date or an amount.");
    await waitFor(() => {
      expect(document.activeElement?.textContent).toContain("All done");
    });
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("closing_with_unsaved_values_asks_first", async () => {
    const server = paperworkServer();
    server.suggested = { ...none, supplier: "Waterworks" };
    const id = server.add("Scan.pdf", {});
    open(server);
    // Nobody typed the suggestion, so nothing is lost with it.
    press(await describeLetter("Scan.pdf"), "Cancel");
    await waitFor(() => {
      expect(page().queryByRole("dialog")).toBeNull();
    });
    let form = await describeLetter("Scan.pdf");
    type(form, "School");
    press(form, "Cancel");
    press(await dialog("Close without saving?"), "Keep editing");
    form = await dialog();
    expect((await form.findByLabelText<HTMLInputElement>("Sender")).value).toBe(
      "School",
    );
    press(form, "Cancel");
    press(await dialog("Close without saving?"), "Close without saving");
    await waitFor(() => {
      expect(page().queryByRole("dialog")).toBeNull();
    });
    expect(supplierOf(server, id)).toBeNull();
  });

  it("the_letter_is_shown_only_where_it_can_be", async () => {
    const server = paperworkServer();
    const [photo, office] = [
      server.add("Photo.jpg", {}),
      server.add("Letter.docx", {}),
    ];
    const types = new Map([
      [photo, "image/jpeg"],
      [office, "application/vnd.oasis.opendocument.text"],
    ]);
    const fetch = server.fetch.bind(server);
    server.fetch = (url, init) => {
      if (url.includes("/content"))
        return new Response("picture", {
          headers: { "content-type": "image/jpeg" },
        });
      const answer = fetch(url, init);
      if (!url.endsWith("/nodes/stat")) return answer;
      const { ids } = JSON.parse(init?.body as string) as { ids: string[] };
      const items = [photo, office]
        .filter((id) => ids.includes(id))
        .map((id) => ({
          ...node(id, server.files.get(id)?.name ?? "", {
            media_type: types.get(id) ?? null,
          }),
          paperwork: none,
        }));
      return Response.json({
        items,
        not_found: ids.filter((id) => !types.has(id)),
      });
    };
    open(server);
    const form = await describeLetter("Photo.jpg");
    press(form, "Show the letter");
    expect(
      (await form.findByRole("img", { name: "Photo.jpg" })).getAttribute("src"),
    ).toBe("blob:list");
    expect(await axeViolations(document.body)).toEqual([]);
    type(form, "School");
    press(form, "Save and next");
    await form.findByText("Letter.docx");
    await form.findByLabelText("Sender");
    expect(form.queryByRole("button", { name: /the letter$/ })).toBeNull();
  });

  it("a_letter_that_was_not_saved_keeps_what_was_typed", async () => {
    const server = paperworkServer();
    server.add("Scan.pdf", {});
    server.add("Next.pdf", {});
    open(server);
    const form = await describeLetter("Scan.pdf");
    const fetch = server.fetch.bind(server);
    server.fetch = (url, init) =>
      init?.method === "PUT"
        ? problem(503, "urn:stube:problem:unavailable")
        : fetch(url, init);
    type(form, "School");
    press(form, "Save and next");
    await form.findByText("Could not confirm that it was saved. Try again.");
    expect(form.getByLabelText<HTMLInputElement>("Sender").value).toBe(
      "School",
    );
    expect(form.getByText("Scan.pdf")).toBeTruthy();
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
    expect(head).toBe(
      '\uFEFF"Name","Folder","Sender","Date","Amount","Currency","Link"',
    );
    expect(lines.pop()).toBe("");
    const cells = lines.map((line) => line.slice(1, -1).split('","'));
    expect(cells.map((row) => row.slice(0, -1))).toEqual([
      [
        "Power.pdf",
        "Home / Bills",
        "Stadtwerke Süd",
        "2026-11-03",
        "84.20",
        "EUR",
      ],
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
    expect(lines.slice(1, -1).map((line) => line.split(",")[0])).toEqual([
      '"Late.pdf"',
      '"Early.pdf"',
    ]);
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
    expect(lines.slice(1, -1).map((line) => line.split(",")[0])).toEqual([
      '"Early.pdf"',
      '"Late.pdf"',
    ]);
  });

  it("waits until the chosen year is on the screen", async () => {
    const server = paperworkServer();
    server.add("New.pdf", { document_date: "2026-01-05" });
    server.add("Old.pdf", { document_date: "2025-01-05" });
    open(server);
    await shows("New.pdf", "Old.pdf");
    const button = page().getByRole<HTMLButtonElement>("button", {
      name: "Download list",
    });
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
    for (const text of typed)
      server.add(text, { supplier: text, amount_minor: -100, currency: "EUR" });
    open(server);
    await waitFor(() => {
      expect(rows()).toHaveLength(typed.length);
    });
    const lines = (await download()).slice(1, -1);
    expect(lines).toHaveLength(typed.length);
    lines.forEach((line, at) => {
      const [name, , sender, , amount] = line.slice(1, -1).split('","');
      expect([name, sender]).toEqual([
        `'${typed[at] ?? ""}`,
        `'${typed[at] ?? ""}`,
      ]);
      expect(amount).toBe("-1.00");
    });
  });

  it("a_german_table_opens_in_a_german_spreadsheet", async () => {
    const server = paperworkServer();
    server.add("Strom; Gas, Wasser.pdf", {
      supplier: "Süd; Nord, West",
      document_date: "2026-11-03",
      amount_minor: 1250,
      currency: "EUR",
    });
    server.add("Miete.pdf", { amount_minor: 123456, currency: "EUR" });
    server.add("Gutschrift.pdf", { amount_minor: -350, currency: "EUR" });
    server.add("Dinar.pdf", { amount_minor: 1, currency: "KWD" });
    server.add("Yen.pdf", { amount_minor: 8420, currency: "JPY" });
    server.add("=1+1", {});
    open(server, "/paperwork", true);
    await waitFor(() => {
      expect(rows()).toHaveLength(6);
    });
    fireEvent.click(
      page().getByRole("button", { name: "Liste herunterladen" }),
    );
    const [head, ...lines] = await savedLines();
    expect(head).toBe(
      '\uFEFF"Name";"Ordner";"Absender";"Datum";"Betrag";"Währung";"Link"',
    );
    expect(lines.pop()).toBe("");
    const cells = lines.map((line) => line.slice(1, -1).split('";"'));
    expect(cells.map((row) => row.slice(0, -1))).toEqual([
      [
        "Strom; Gas, Wasser.pdf",
        "Eigene Dateien / Bills",
        "Süd; Nord, West",
        "2026-11-03",
        "12,50",
        "EUR",
      ],
      ["Miete.pdf", "Eigene Dateien / Bills", "", "", "1234,56", "EUR"],
      ["Gutschrift.pdf", "Eigene Dateien / Bills", "", "", "-3,50", "EUR"],
      ["Dinar.pdf", "Eigene Dateien / Bills", "", "", "0,001", "KWD"],
      ["Yen.pdf", "Eigene Dateien / Bills", "", "", "8420", "JPY"],
      ["'=1+1", "Eigene Dateien / Bills", "", "", "", ""],
    ]);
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

describe("Hub saves the list", () => {
  interface SavedTable {
    name: string;
    type: string;
    text: string;
  }
  const saving = (tables: SavedTable[], saved = true) => ({
    save: () => Promise.resolve({ saved }),
    saveText: async (request: {
      name: string;
      type: "text/csv";
      text: () => Promise<string>;
    }) => {
      tables.push({
        name: request.name,
        type: request.type,
        text: await request.text(),
      });
      return await Promise.resolve({ saved });
    },
  });

  it.each([
    ["English", false, "Paperwork.csv", "Download list", "84.20", "Currency"],
    [
      "German",
      true,
      "Unterlagen.csv",
      "Liste herunterladen",
      "84,20",
      "Währung",
    ],
  ])(
    "hub_saves_the_same_table_as_the_browser in %s",
    async (_, german, name, button, amount, currency) => {
      const server = paperworkServer();
      server.add("=1+1", {
        supplier: "Stadtwerke",
        document_date: "2026-11-03",
        amount_minor: 8420,
        currency: "EUR",
      });
      open(server, "/paperwork", german);
      await waitFor(() => {
        expect(rows()).toHaveLength(1);
      });
      fireEvent.click(page().getByRole("button", { name: button }));
      const browser = await savedLines();
      expect(saved?.name).toBe(name);
      expect(browser[0]).toContain(`"${currency}"`);
      expect(browser.join("\r\n")).toContain("'=1+1");
      expect(browser.join("\r\n")).toContain(amount);

      await cleanup?.();
      cleanup = undefined;
      document.body.replaceChildren();
      saved = undefined;

      const tables: SavedTable[] = [];
      open(server, "/paperwork", german, saving(tables));
      await waitFor(() => {
        expect(rows()).toHaveLength(1);
      });
      fireEvent.click(page().getByRole("button", { name: button }));
      await waitFor(() => {
        expect(tables).toHaveLength(1);
      });
      expect(tables[0]).toEqual({
        name,
        type: "text/csv",
        text: browser.join("\r\n"),
      });
    },
  );

  it("an_older_hub_keeps_the_hint", async () => {
    const server = paperworkServer();
    server.add("Power.pdf", {});
    open(server, "/paperwork", false, {
      save: () => Promise.resolve({ saved: true }),
    });
    await shows("Power.pdf");

    page().getByText("To download this list, open Files in a browser.");
    expect(page().queryByRole("button", { name: "Download list" })).toBeNull();
  });

  it("cancelling_says_nothing", async () => {
    const server = paperworkServer();
    server.add("Power.pdf", {});
    const tables: SavedTable[] = [];
    const ctx = open(server, "/paperwork", false, saving(tables, false));
    await shows("Power.pdf");

    fireEvent.click(page().getByRole("button", { name: "Download list" }));
    await waitFor(() => {
      expect(tables).toHaveLength(1);
    });
    expect(ctx.calls.toast).toEqual([]);
    await waitFor(() => {
      expect(
        page().getByRole<HTMLButtonElement>("button", { name: "Download list" })
          .disabled,
      ).toBe(false);
    });
  });

  it("a_failed_save_says_so", async () => {
    const server = paperworkServer();
    server.add("Power.pdf", {});
    let failure = Object.assign(new Error("no"), { code: "failed" });
    const ctx = open(server, "/paperwork", false, {
      save: () => Promise.resolve({ saved: true }),
      saveText: () => Promise.reject(failure),
    });
    await shows("Power.pdf");
    const button = page().getByRole<HTMLButtonElement>("button", {
      name: "Download list",
    });

    fireEvent.click(button);
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "The list could not be saved. Try again.",
      );
    });
    expect(ctx.calls.toast.at(-1)?.opts?.kind).toBe("error");
    await waitFor(() => {
      expect(button.disabled).toBe(false);
    });

    failure = Object.assign(new Error("too large"), { code: "too-large" });
    fireEvent.click(button);
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "The list is too large to save here. Choose a year to make it smaller, or open Files in a browser to download it.",
      );
    });
    expect(ctx.calls.toast.at(-1)?.opts?.kind).toBe("error");
  });

  it("a_failed_read_in_hub_says_not_saved", async () => {
    const server = paperworkServer(1);
    server.add("1", {});
    server.add("2", {});
    const tables: SavedTable[] = [];
    const ctx = open(server, "/paperwork", false, saving(tables));
    await shows("1");
    server.refuse = pageFails;

    fireEvent.click(page().getByRole("button", { name: "Download list" }));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "The list could not be read to its end, so no file was saved. Try again.",
      );
    });
    expect(tables).toEqual([]);
  });

  it.each<[string, boolean | "du", string, string, string, string]>([
    [
      "English",
      false,
      "Download list",
      "Choose a year",
      "The list is too large to save here. Choose a year to make it smaller, or open Files in a browser to download it.",
      "The list is too large to save here. Open Files in a browser to download it.",
    ],
    [
      "German",
      "du",
      "Liste herunterladen",
      "Wähle ein Jahr",
      "Die Liste ist zu groß, um sie hier zu speichern. Wähle ein Jahr, um sie kleiner zu machen, oder öffne „Dateien“ im Browser, um sie herunterzuladen.",
      "Die Liste ist zu groß, um sie hier zu speichern. Öffne „Dateien“ im Browser, um sie herunterzuladen.",
    ],
    [
      "formal German",
      true,
      "Liste herunterladen",
      "Wählen Sie ein Jahr",
      "Die Liste ist zu groß, um sie hier zu speichern. Wählen Sie ein Jahr, um sie kleiner zu machen, oder öffnen Sie „Dateien“ im Browser, um sie herunterzuladen.",
      "Die Liste ist zu groß, um sie hier zu speichern. Öffnen Sie „Dateien“ im Browser, um sie herunterzuladen.",
    ],
  ])(
    "a_too_large_list_says_so_in_%s",
    async (_, german, button, choose, withoutYear, withYear) => {
      const server = paperworkServer();
      server.add("Power.pdf", { document_date: "2026-11-03" });
      const fail = () =>
        Promise.reject(
          Object.assign(new Error("too large"), { code: "too-large" }),
        );
      const ctxYear = open(server, "/paperwork?year=2026", german, {
        save: () => Promise.resolve({ saved: true }),
        saveText: fail,
      });
      await shows("Power.pdf");
      fireEvent.click(page().getByRole("button", { name: button }));
      await waitFor(() => {
        expect(ctxYear.calls.toast.at(-1)?.message).toBe(withYear);
      });
      expect(ctxYear.calls.toast.at(-1)?.message).not.toContain(choose);
      await cleanup?.();
      cleanup = undefined;
      document.body.replaceChildren();

      const ctxAll = open(server, "/paperwork", german, {
        save: () => Promise.resolve({ saved: true }),
        saveText: fail,
      });
      await shows("Power.pdf");
      fireEvent.click(page().getByRole("button", { name: button }));
      await waitFor(() => {
        expect(ctxAll.calls.toast.at(-1)?.message).toBe(withoutYear);
      });
    },
  );

  it("a double tap saves once", async () => {
    const server = paperworkServer();
    server.add("Power.pdf", {});
    let release!: (value: { saved: boolean }) => void;
    const answer = new Promise<{ saved: boolean }>((resolve) => {
      release = resolve;
    });
    let calls = 0;
    const ctx = open(server, "/paperwork", false, {
      save: () => Promise.resolve({ saved: true }),
      saveText: async (request) => {
        calls += 1;
        await request.text();
        return await answer;
      },
    });
    await shows("Power.pdf");
    const button = page().getByRole<HTMLButtonElement>("button", {
      name: "Download list",
    });

    fireEvent.click(button);
    fireEvent.click(button);
    await waitFor(() => {
      expect(calls).toBe(1);
    });
    expect(ctx.calls.saveTexts).toHaveLength(1);
    release({ saved: true });
    await waitFor(() => {
      expect(button.disabled).toBe(false);
    });
    expect(calls).toBe(1);
  });
});

it("lists_paperwork_in_german", async () => {
  const server = paperworkServer();
  server.add("Strom.pdf", {
    supplier: "Stadtwerke",
    document_date: "2026-11-03",
    amount_minor: 8420,
    currency: "EUR",
  });
  server.add("Scan.pdf", {});
  open(server, "/paperwork", true);
  await shows("Strom.pdf", "Scan.pdf");
  expect(rows()[0]?.slice(0, 3)).toEqual([
    "Strom.pdf",
    "Stadtwerke",
    "03.11.2026",
  ]);
  for (const name of ["Absender", "Datum des Briefs", "Betrag"])
    page().getByRole("button", { name });
  page().getByRole("button", { name: "„Strom.pdf“ im Ordner anzeigen" });
  page().getByRole("button", { name: "Angaben zu „Scan.pdf“ ergänzen" });
  await page().findByRole("checkbox", { name: "Ohne Angaben" });
  expect(await axeViolations(document.body)).toEqual([]);

  fireEvent.click(page().getByRole("combobox", { name: "Jahr" }));
  fireEvent.click(await page().findByRole("option", { name: "2026" }));
  await shows("Strom.pdf");
  fireEvent.click(page().getByRole("button", { name: "Liste herunterladen" }));
  const [head, first] = await savedLines();
  expect(saved?.name).toBe("Unterlagen 2026.csv");
  expect(head).toContain(
    '"Name";"Ordner";"Absender";"Datum";"Betrag";"Währung";"Link"',
  );
  expect(first).toContain('"Eigene Dateien / Bills"');

  fireEvent.input(page().getByLabelText("Unterlagen durchsuchen"), {
    target: { value: "miete" },
  });
  await page().findByText(
    "Versuchen Sie es mit einem anderen Jahr oder anderen Wörtern.",
  );
});

it("adds_details_one_letter_after_the_other_in_german", async () => {
  const server = paperworkServer();
  for (const name of ["Strom.pdf", "Miete.pdf"]) server.add(name, {});
  open(server, "/paperwork?details=none", true);
  await shows("Strom.pdf", "Miete.pdf");
  fireEvent.click(
    page().getByRole("button", { name: "Angaben zu „Strom.pdf“ ergänzen" }),
  );
  const form = within(
    await page().findByRole("dialog", { name: "Angaben ergänzen" }),
  );
  fireEvent.input(await form.findByLabelText("Absender"), {
    target: { value: "Stadtwerke" },
  });
  expect(await axeViolations(document.body)).toEqual([]);
  fireEvent.click(form.getByRole("button", { name: "Speichern und weiter" }));
  await form.findByText("Gespeichert. Nächster Brief: „Miete.pdf“");
  fireEvent.input(await form.findByLabelText("Absender"), {
    target: { value: "Vermieter" },
  });
  fireEvent.click(form.getByRole("button", { name: "Abbrechen" }));
  const asked = within(
    await page().findByRole("dialog", { name: "Ohne Speichern schließen?" }),
  );
  asked.getByText(
    "Was Sie zu „Miete.pdf“ eingegeben haben, ist nicht gespeichert.",
  );
  fireEvent.click(asked.getByRole("button", { name: "Weiter bearbeiten" }));
  fireEvent.click(
    await form.findByRole("button", { name: "Speichern und weiter" }),
  );
  const end = within(
    await page().findByRole("dialog", { name: "Alles erledigt" }),
  );
  end.getByText("Das war der letzte Brief ohne Angaben in dieser Liste.");
  fireEvent.click(end.getByRole("button", { name: "Schließen" }));
  await page().findByText(
    "Jeder Brief hat einen Absender, ein Datum oder einen Betrag.",
  );
});
