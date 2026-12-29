import { type Api, SESSION } from "./backend.ts";
import { BROKEN, BUSY, HARMFUL, INNER_DRAWN, INNER_REFUSED, LETTER, LONG, PAGE_AS_PDF, PROTECTED, SCAN } from "./pdf-files.ts";

const uuid = (n: number): string => `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const node = (n: number, name: string, size: number | null) => ({
  id: `stube:files:${size === null ? "folder" : "file"}:${uuid(n)}`,
  kind: size === null ? "folder" : "file",
  name,
  size,
  media_type: size === null ? null : "application/pdf",
  modified_at: "2026-12-12T18:02:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
});

export const HOME = node(1, "Home", null);
const FILES: readonly (readonly [string, () => Buffer])[] = [
  ["Ferry tickets.pdf", () => LETTER],
  ["Handbook.pdf", () => LONG],
  ["Scan.pdf", () => SCAN],
  ["Harmful.pdf", () => HARMFUL],
  ["Protected.pdf", () => PROTECTED],
  ["Broken.pdf", () => BROKEN],
  ["Web page.pdf", () => PAGE_AS_PDF],
  ...Object.entries({ ...INNER_REFUSED, ...INNER_DRAWN }).map(([name, make]) => [`Inside, ${name}.pdf`, make] as const),
  ...Object.entries(BUSY).map(([name, make]) => [`Busy, ${name}.pdf`, make] as const),
];
const NODES = FILES.map(([name], at) => node(10 + at, name, 4096));

/** A home folder of PDFs. A file named in `gone` is no longer shared with the person. */
export function household(gone: ReadonlySet<string> = new Set()): Api {
  const page = (items: unknown[]) => ({ body: { items, next_cursor: null, state: "s1" } });
  return ({ path }) => {
    const { pathname } = new URL(path, "http://stube.test");
    if (pathname === "/api/files/v1/spaces")
      return page([{ id: "sp_home", kind: "home", name: null, root: HOME.id, state: "s1" }]);
    const [, id, rest] = /^\/api\/files\/v1\/(?:nodes|folders|files)\/([^/]+)(?:\/(.+))?$/.exec(pathname) ?? [];
    const target = [HOME, ...NODES].find((file) => file.id.endsWith(`:${id ?? ""}`));
    if (target && gone.has(target.name))
      return {
        status: 404,
        type: "application/problem+json",
        body: { type: "urn:stube:problem:not-found", title: "Not found", status: 404 },
      };
    if (target && rest === "children") return page(target === HOME ? NODES : []);
    if (target && rest === "path") return page(target === HOME ? [] : [HOME]);
    if (target && rest === "content")
      return { type: "application/pdf", body: FILES.find(([name]) => name === target.name)![1]() };
    if (target && !rest) return { body: target };
    if (pathname.endsWith("/changes"))
      return { body: { created: [], updated: [], destroyed: [], new_state: "s1", has_more: false } };
    if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
    if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
    return pathname.startsWith("/api/") ? page([]) : undefined;
  };
}
