/**
 * The place Paperwork (household-paperwork D5): the search names the files, and `nodes/stat` says
 * what they hold now. So a file that left paperwork leaves the list before the search knows it.
 */
import { type ApiAccess, type ModuleContext, ProblemError } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { type FileNode, type Space, getPath } from "./api.ts";
import { canonicalLink } from "./link.ts";
import { type Paperwork, decimal, isEmpty, justNoted } from "./paperwork.ts";
import { locationOf } from "./search.ts";
import { withOwner } from "./shared-space.ts";
import type { FilesTexts } from "./texts/files.ts";
import type { LettersTexts } from "./texts/letters-en.ts";

export interface Filter {
  /** Four digits, or empty for all years. */
  readonly year: string;
  readonly words: string;
  /** Only letters without sender, date and amount, of every year. */
  readonly bare: boolean;
}
export type PaperworkFile = components["schemas"]["FilesNode"] & {
  readonly paperwork: Paperwork;
};

/** The most files that a search with words answers over all its pages. */
export const BEST = 200;
const PAGE = 100;
/** A chosen year is read up to here before it shows, so that it can be sorted. */
const YEAR = 500;
const FOLDERS_AT_ONCE = 4;

const PATH = "/paperwork";

export function paperworkPath({ year, words, bare }: Filter): string {
  const query = new URLSearchParams();
  if (year) query.set("year", year);
  if (words) query.set("q", words);
  if (bare) query.set("details", "none");
  return query.size > 0 ? `${PATH}?${query.toString()}` : PATH;
}
export const filterOf = (query: URLSearchParams): Filter => ({
  year: /^\d{4}$/.exec(query.get("year") ?? "")?.[0] ?? "",
  words: query.get("q") ?? "",
  bare: query.get("details") === "none",
});

export const isBare = ({ paperwork }: PaperworkFile): boolean =>
  isEmpty(paperwork);

const FILTERS = { type: "files/file", "facet.paperwork": "yes" };

/** What the paperwork that the person can see may be narrowed to: its years, the newest first. */
export async function choicesOf(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<{ readonly years: readonly string[]; readonly bare: boolean }> {
  const query = {
    ...FILTERS,
    facets: "paperwork_year,paperwork_details",
    limit: "1",
  };
  const { data } = await createApiClient<paths>(api).GET("/api/v1/search", {
    params: { query },
    signal,
  });
  const valuesOf = (wanted: string): string[] =>
    (data.facets.find(({ key }) => key === wanted)?.values ?? []).map(
      ({ value }) => value,
    );
  return {
    years: valuesOf("paperwork_year").sort((a, b) => b.localeCompare(a)),
    bare: valuesOf("paperwork_details").includes("none"),
  };
}

const wordsIn = (text: string): string[] =>
  text.toLowerCase().split(/\s+/).filter(Boolean);

/** The files of one filter, page by page. */
export class PaperworkPages {
  readonly #api: ApiAccess;
  readonly filter: Filter;
  readonly #signal: AbortSignal;
  readonly #seen = new Set<string>();
  #cursor: string | null = null;
  #found = 0;
  rows: readonly PaperworkFile[] = [];

  constructor(api: ApiAccess, filter: Filter, signal: AbortSignal) {
    this.#api = api;
    this.filter = { ...filter, words: filter.words.trim() };
    this.#signal = signal;
  }

  /** Whether another filter, or a new look at the same one, took the place of this one. */
  get over(): boolean {
    return this.#signal.aborted;
  }

  get more(): boolean {
    return this.#cursor !== null;
  }

  /** Whether the search leaves out files that match less well. */
  get cut(): boolean {
    return this.filter.words !== "" && (this.more || this.#found >= BEST);
  }

  /** Whether `rows` is all there is, so that sorting it is no half answer. */
  get whole(): boolean {
    return !this.more && !this.cut;
  }

  async first(): Promise<void> {
    await this.#page();
    // The search learns of a change a moment later; this window knows its own.
    const early = await this.#read(
      justNoted().filter((id) => !this.#seen.has(id)),
    );
    const words = wordsIn(this.filter.words);
    const held = early.filter(({ name, paperwork }) => {
      const text = `${name} ${paperwork.supplier ?? ""}`.toLowerCase();
      return words.every((word) => text.includes(word));
    });
    this.#add(held, true);
    while (this.filter.year && this.more && this.rows.length < YEAR)
      await this.#page();
  }

  /** Reads on until there are more rows, or no more pages. */
  async next(): Promise<void> {
    const before = this.rows.length;
    while (this.more && this.rows.length === before) await this.#page();
  }

  /** Puts what the person just saved into its row, so that nothing has to be read again. */
  note(id: string, paperwork: Paperwork): void {
    this.rows = this.rows.map((row) =>
      row.id === id ? { ...row, paperwork } : row,
    );
  }

  async all(): Promise<readonly PaperworkFile[]> {
    await this.first();
    while (this.more) await this.#page();
    return this.rows;
  }

  async #page(): Promise<void> {
    const { year, words, bare } = this.filter;
    const query = {
      ...FILTERS,
      limit: String(PAGE),
      ...(year && { "facet.paperwork_year": year }),
      ...(bare && { "facet.paperwork_details": "none" }),
      ...(words && { query: words, mode: "lexical" }),
      ...(this.#cursor !== null && { cursor: this.#cursor }),
    };
    const { data } = await createApiClient<paths>(this.#api).GET(
      "/api/v1/search",
      {
        params: { query },
        signal: this.#signal,
      },
    );
    const ids = data.items
      .map(({ id }) => id)
      .filter((id) => !this.#seen.has(id));
    const rows = await this.#read(ids);
    this.#cursor = data.next_cursor ?? null;
    this.#found += data.items.length;
    this.#add(rows, false);
  }

  #add(rows: readonly PaperworkFile[], first: boolean): void {
    for (const { id } of rows) this.#seen.add(id);
    this.rows = first ? [...rows, ...this.rows] : [...this.rows, ...rows];
  }

  /** The files among `ids` that are paperwork of the filter's year now, in that order. */
  async #read(ids: readonly string[]): Promise<PaperworkFile[]> {
    if (ids.length === 0) return [];
    const { data } = await createApiClient<paths>(this.#api).POST(
      "/api/files/v1/nodes/stat",
      {
        body: { ids: [...ids] },
        signal: this.#signal,
      },
    );
    const known = new Map(data.items.map((item) => [item.id, item]));
    return ids.flatMap((id) => {
      const item = known.get(id);
      const paperwork = item?.paperwork;
      if (!item || !paperwork) return [];
      const { year, bare } = this.filter;
      const left =
        (year && !paperwork.document_date?.startsWith(year)) ||
        (bare && !isEmpty(paperwork));
      return left ? [] : [{ ...item, paperwork }];
    });
  }
}

export type Column = "name" | "supplier" | "date" | "amount";
export interface Order {
  readonly column: Column;
  readonly direction: "ascending" | "descending";
}

/** `rows` in `order`; what has no value stands last either way. */
export function sorted(
  rows: readonly PaperworkFile[],
  order: Order,
  collator: Intl.Collator,
): PaperworkFile[] {
  const value = ({
    name,
    paperwork,
  }: PaperworkFile): string | number | null | undefined =>
    ({
      name,
      supplier: paperwork.supplier,
      date: paperwork.document_date,
      amount: paperwork.amount_minor,
    })[order.column];
  const sign = order.direction === "ascending" ? 1 : -1;
  return [...rows].sort((a, b) => {
    const [x, y] = [value(a), value(b)];
    if (x == null || y == null) return Number(x == null) - Number(y == null);
    if (typeof x === "number" && typeof y === "number")
      // Different currencies cannot be compared, so each stands together.
      return (
        collator.compare(
          a.paperwork.currency ?? "",
          b.paperwork.currency ?? "",
        ) || sign * (x - y)
      );
    return sign * collator.compare(String(x), String(y));
  });
}

/** The name of the folder of each of `rows`, by its ID; empty when it cannot be seen any more. */
async function foldersOf(
  api: ApiAccess,
  rows: readonly PaperworkFile[],
  spaces: readonly Space[],
  names: FilesTexts["places"],
  signal: AbortSignal,
): Promise<Map<string, string>> {
  const one = new Map(rows.map(({ id, parent }) => [parent ?? id, id]));
  const left = [...one];
  const folders = new Map<string, string>();
  const work = async (): Promise<void> => {
    for (let next = left.pop(); next; next = left.pop()) {
      const [folder, file] = next;
      const above = await getPath(api, file, signal).catch((error: unknown) => {
        if (error instanceof ProblemError && error.status === 404) return null;
        throw error;
      });
      folders.set(
        folder,
        above
          ? locationOf(await withOwner(api, above, spaces), spaces, names)
          : "",
      );
    }
  };
  await Promise.all(Array.from({ length: FOLDERS_AT_ONCE }, work));
  return folders;
}

/** What people typed or named, so that no spreadsheet runs it as a formula. */
const asText = (text: string): string =>
  /^\s*[=+\-@\uFF0B\uFF0D\uFF1D\uFF20]|^[\t\r\n]/.test(text)
    ? `'${text}`
    : text;
const quoted = (cell: string): string => `"${cell.replaceAll('"', '""')}"`;

/** Whether `locale` writes `12,50`. */
const hasComma = (locale: string): boolean =>
  new Intl.NumberFormat(locale)
    .formatToParts(0.5)
    .some(({ type, value }) => type === "decimal" && value === ",");

/**
 * The table of `rows` as CSV, with the byte order mark that spreadsheets need for umlauts. A
 * spreadsheet reads numbers in its own language, and separates cells with `;` where numbers have a
 * comma, so the table follows the language of the page.
 */
export async function tableOf(
  ctx: Pick<ModuleContext, "api" | "basePath" | "session">,
  rows: readonly PaperworkFile[],
  spaces: readonly Space[],
  names: FilesTexts["places"],
  head: LettersTexts["head"],
  signal: AbortSignal,
): Promise<string> {
  const folders = await foldersOf(ctx.api, rows, spaces, names, signal);
  const comma = hasComma(ctx.session.locale);
  const lines = rows.map((row) => {
    const {
      supplier,
      document_date: date,
      amount_minor: amount,
      currency,
    } = row.paperwork;
    return [
      asText(row.name),
      asText(folders.get(row.parent ?? row.id) ?? ""),
      asText(supplier ?? ""),
      date ?? "",
      amount == null || !currency
        ? ""
        : decimal(amount, currency).replace(".", comma ? "," : "."),
      amount == null ? "" : (currency ?? ""),
      canonicalLink(
        ctx.api,
        ctx.basePath,
        row as Pick<FileNode, "id" | "kind">,
      ),
    ];
  });
  return `\uFEFF${[head, ...lines].map((cells) => `${cells.map(quoted).join(comma ? ";" : ",")}\r\n`).join("")}`;
}
