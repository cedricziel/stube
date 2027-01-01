/** Supplier, date and amount of a file (household-paperwork): how people type and read them. */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { type FileNode, pathId } from "./api.ts";
import type { PaperworkTexts } from "./texts/paperwork.ts";

export type Paperwork = components["schemas"]["Paperwork"];
export type FilePaperwork = components["schemas"]["FilePaperwork"];

/** What stands in the fields, as typed. */
export interface Draft {
  supplier: string;
  /** `YYYY-MM-DD`, or empty. */
  date: string;
  amount: string;
  currency: string;
}

/** The currencies that the server knows, by their digits after the point (`paperwork.rs`). */
const CURRENCIES: readonly (readonly [number, string])[] = [
  [0, "BIF CLP DJF GNF ISK JPY KMF KRW PYG RWF UGX VND VUV XAF XOF XPF"],
  [
    2,
    "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BMD BND BOB BRL BSD BTN BWP " +
      "BYN BZD CAD CDF CHF CNY COP CRC CUP CVE CZK DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP " +
      "GEL GHS GIP GMD GTQ GYD HKD HNL HTG HUF IDR ILS INR IRR JMD KES KGS KHR KPW KYD KZT " +
      "LAK LBP LKR LRD LSL MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN " +
      "NIO NOK NPR NZD PAB PEN PGK PHP PKR PLN QAR RON RSD RUB SAR SBD SCR SDG SEK SGD SHP " +
      "SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TOP TRY TTD TWD TZS UAH USD UYU UZS VED " +
      "VES WST XCD XCG YER ZAR ZMW ZWG",
  ],
  [3, "BHD IQD JOD KWD LYD OMR TND"],
];
/** The browser's own digits differ for some, and one digit off is ten times the amount. */
export const DIGITS: ReadonlyMap<string, number> = new Map(
  CURRENCIES.flatMap(([digits, codes]) =>
    codes.split(" ").map((code) => [code, digits] as const),
  ),
);

const GROUPED =
  /^(?:[1-9]\d{0,2}(?:([.,' ])\d{3})(?:\1\d{3})*|[1-9]\d?(?:,\d\d)+,\d{3}|\d+)$/;

/**
 * The amount in the smallest unit of `currency`, as people write it: `84,20`, `84.2`, `1.234,50`,
 * `1 234.50 €`, `84,-` or `-12`. Undefined when it is no amount or has more digits than the
 * currency. Built from the digits as text, so nothing is rounded.
 */
export function readAmount(
  typed: string,
  currency: string,
): number | undefined {
  const digits = DIGITS.get(currency);
  if (digits === undefined) return undefined;
  const names = [currency, symbolOf(currency)].map((name) =>
    name.toUpperCase(),
  );
  const bare = (text: string): string =>
    names
      .reduce(
        (rest, name) =>
          rest.startsWith(name)
            ? rest.slice(name.length)
            : rest.endsWith(name)
              ? rest.slice(0, -name.length)
              : rest,
        text,
      )
      .trim();
  const said = bare(
    typed
      .toUpperCase()
      .replace(/\s+/g, " ")
      .replace(/[−–—]/g, "-")
      .replace(/’/g, "'")
      .trim(),
  )
    // "84,-" is how a price without cents is written.
    .replace(/[.,]-{0,2}$/, "");
  const minus = said.startsWith("-");
  const text = minus ? bare(said.slice(1).trim()) : said;

  const at = Math.max(text.lastIndexOf("."), text.lastIndexOf(","));
  const tail = text.slice(at + 1);
  const isPart =
    at >= 0 &&
    /^\d+$/.test(tail) &&
    tail.length <= digits &&
    !text.slice(0, at).includes(text.charAt(at));
  const whole = isPart ? text.slice(0, at) || "0" : text;
  if (!GROUPED.test(whole)) return undefined;
  const units = BigInt(
    whole.replace(/\D/g, "") + (isPart ? tail : "").padEnd(digits, "0"),
  );
  if (units > BigInt(Number.MAX_SAFE_INTEGER)) return undefined;
  return units === 0n || !minus ? Number(units) : -Number(units);
}

function symbolOf(currency: string): string {
  const parts = new Intl.NumberFormat("en", {
    style: "currency",
    currency,
    currencyDisplay: "narrowSymbol",
  }).formatToParts(0);
  return parts.find((part) => part.type === "currency")?.value ?? currency;
}

/** The exact decimal number, `-84.20`. Browsers format it as it is; the types know numbers only. */
export function decimal(minor: number, currency: string): string {
  const digits = DIGITS.get(currency) ?? 2;
  const text = String(Math.abs(minor)).padStart(digits + 1, "0");
  const at = text.length - digits;
  return `${minor < 0 ? "-" : ""}${text.slice(0, at)}${digits > 0 ? `.${text.slice(at)}` : ""}`;
}

/** The amount as `locale` writes it, such as `84,20 €`. */
export function showAmount(
  minor: number,
  currency: string,
  locale: string,
): string {
  const digits = DIGITS.get(currency) ?? 2;
  return new Intl.NumberFormat(locale, {
    style: "currency",
    currency,
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(decimal(minor, currency) as unknown as bigint);
}

/** The day on the letter, which has no time zone. */
export const showDay = (day: string, locale: string): string =>
  new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeZone: "UTC",
  }).format(new Date(day));

const LAST_CURRENCY = "stube.files.paperwork.currency";

/** The fields for `values`. The currency used last on this device is proposed, at first the euro. */
export function draftOf(
  values: Paperwork | null | undefined,
  locale: string,
): Draft {
  const { amount_minor: amount, currency } = values ?? {};
  const last = localStorage.getItem(LAST_CURRENCY) ?? "";
  const point = new Intl.NumberFormat(locale)
    .formatToParts(0.5)
    .find((p) => p.type === "decimal")?.value;
  return {
    supplier: values?.supplier ?? "",
    date: values?.document_date ?? "",
    amount:
      amount == null || !currency
        ? ""
        : decimal(amount, currency).replace(".", point === "," ? "," : "."),
    currency: currency ?? (DIGITS.has(last) ? last : "EUR"),
  };
}

/** The values in the fields; undefined while the amount cannot be read. */
export function valuesOf(draft: Draft): Paperwork | undefined {
  const amount =
    draft.amount.trim() === ""
      ? null
      : readAmount(draft.amount, draft.currency);
  if (amount === undefined) return undefined;
  return {
    supplier: draft.supplier.trim() || null,
    document_date: draft.date || null,
    amount_minor: amount,
    currency: amount === null ? null : draft.currency,
  };
}

export const isEmpty = (values: Paperwork): boolean =>
  Object.values(values).every((value) => value === null);

export const sameValues = (
  a: Paperwork | null | undefined,
  b: Paperwork | null | undefined,
): boolean =>
  (a?.supplier ?? null) === (b?.supplier ?? null) &&
  (a?.document_date ?? null) === (b?.document_date ?? null) &&
  (a?.amount_minor ?? null) === (b?.amount_minor ?? null) &&
  (a?.currency ?? null) === (b?.currency ?? null) &&
  !a === !b;

/** Files that got values from this page, the latest first. */
let noted: readonly string[] = [];
const told = new Set<() => void>();
const NOTED = 50;

/** Search learns of new values a moment later, so a list asks for these as well. */
export const justNoted = (): readonly string[] => noted;

/** Calls `changed` after each change from this page; the answer ends it. */
export function onNoted(changed: () => void): () => void {
  told.add(changed);
  return () => {
    told.delete(changed);
  };
}
function tell(id: string, has: boolean): void {
  noted = [
    ...(has ? [id] : []),
    ...noted.filter((other) => other !== id),
  ].slice(0, NOTED);
  for (const changed of told) changed();
}

const of = (id: string) => ({ id: pathId(id) });

/** Null when the person may not see the file any more, or the server is older than this page. */
export async function readPaperwork(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<FilePaperwork | null> {
  try {
    const { data } = await createApiClient<paths>(api).GET(
      "/api/files/v1/nodes/{id}/paperwork",
      {
        params: { path: of(id) },
        signal,
      },
    );
    return data;
  } catch (error) {
    if (error instanceof ProblemError && error.status === 404) return null;
    throw error;
  }
}

/** Refused with 412 when the file changed since `etag`. */
export async function savePaperwork(
  api: ApiAccess,
  id: string,
  etag: string,
  values: Paperwork,
): Promise<FilePaperwork> {
  const { data } = await createApiClient<paths>(api).PUT(
    "/api/files/v1/nodes/{id}/paperwork",
    {
      params: { path: of(id), header: { "If-Match": etag } },
      body: values,
    },
  );
  if (values.currency) localStorage.setItem(LAST_CURRENCY, values.currency);
  tell(id, true);
  return data;
}

/** Someone else changed the values since they were read; `now` holds theirs. */
export class Overtaken extends Error {
  readonly now: FilePaperwork;
  constructor(now: FilePaperwork) {
    super("Someone else changed the values");
    this.now = now;
  }
}

/** Writes `values` over those of `file`, and throws {@link Overtaken} rather than replace unseen ones. */
export async function replacePaperwork(
  api: ApiAccess,
  id: string,
  file: FilePaperwork,
  values: Paperwork,
  signal: AbortSignal,
): Promise<FilePaperwork> {
  try {
    return await savePaperwork(api, id, file.etag, values);
  } catch (error) {
    if (!(error instanceof ProblemError && error.status === 412)) throw error;
    const now = await readPaperwork(api, id, signal);
    if (!now) throw error;
    // An earlier try of ours arrived and only its answer was lost.
    if (sameValues(now.paperwork, values)) return now;
    // Something else about the file changed, such as its name.
    if (sameValues(now.paperwork, file.paperwork))
      return savePaperwork(api, id, now.etag, values);
    throw new Overtaken(now);
  }
}

/** The values as one line; null without any. */
export function sentence(
  values: Paperwork | null | undefined,
  locale: string,
): string | null {
  const parts = [
    values?.supplier,
    values?.document_date ? showDay(values.document_date, locale) : null,
    values?.amount_minor != null && values.currency
      ? showAmount(values.amount_minor, values.currency, locale)
      : null,
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(", ") : null;
}

/** Why nothing was saved, for the person. */
export function refusal(
  error: unknown,
  locale: string,
  texts: PaperworkTexts["refused"],
): string {
  if (error instanceof Overtaken)
    return texts.overtaken(sentence(error.now.paperwork, locale));
  // No answer came, so nobody knows whether it was saved.
  if (!(error instanceof ProblemError)) return texts.unsure;
  const { status, title } = error;
  if (status === 403) return texts.forbidden;
  if (status === 404) return texts.gone;
  return status === 503 ? texts.unsure : texts.other(title);
}

export async function removePaperwork(
  api: ApiAccess,
  id: string,
): Promise<void> {
  await createApiClient<paths>(api).DELETE(
    "/api/files/v1/nodes/{id}/paperwork",
    {
      params: { path: of(id) },
    },
  );
  tell(id, false);
}

/** Writes `values` for a letter that was just uploaded. */
export const noteLetter = (
  api: ApiAccess,
  letter: FileNode,
  values: Paperwork,
): Promise<FilePaperwork> =>
  savePaperwork(api, letter.id, `"${String(letter.version)}"`, values);

/**
 * Writes `values` for a file that has none, whatever else about it changed. Answers what the file
 * holds then: the values of somebody who was faster stay. Null when the file is gone.
 */
export async function fillPaperwork(
  api: ApiAccess,
  id: string,
  values: Paperwork,
  signal: AbortSignal,
): Promise<FilePaperwork | null> {
  const now = await readPaperwork(api, id, signal);
  if (!now || now.paperwork) return now;
  return savePaperwork(api, id, now.etag, values);
}
