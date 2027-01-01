import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, FILES_DIST, SESSION, SHELL_DIST, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost, toolbar } from "./files-host.ts";
import { letterPhotos } from "./letter-photos.ts";
import { moduleHost } from "./module-host.ts";
import { noteStore } from "./note-store.ts";
import { BILL, LETTER } from "./pdf-files.ts";

/**
 * Walks to every screen the Files, Photos and Tasks guides show, so a control a guide names cannot
 * go missing unnoticed. A failure names the guide to update. Set `GUIDE_SHOTS` to the `docs/images`
 * folder to save the pictures too.
 */
const shots = process.env["GUIDE_SHOTS"];
// A small window: the text stays readable where the guide shows the picture narrower.
const WIDE = { width: 820, height: 560 };
const PHONE = { width: 390, height: 640 };

const uuid = (n: number): string => `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const account = (n: number): string => `stube:core:account:${uuid(n)}`;
const GRACE = account(33);
const ADA = account(34);
const people = [
  { id: SESSION.account_id, display_name: "Sam", username: "sam", role: "owner" },
  { id: GRACE, display_name: "Grace", username: "grace", role: "member" },
  { id: ADA, display_name: "Ada", username: "ada", role: "member" },
];

const node = (n: number, name: string, media: string | null, size: number, modified: string) => ({
  id: `stube:files:${media ? "file" : "folder"}:${uuid(n)}`,
  kind: media ? "file" : "folder",
  name,
  size: media ? size : null,
  media_type: media,
  modified_at: modified,
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
});
const HOME = node(1, "Home", null, 0, "2026-12-01T10:00:00Z");
const TRIP = node(2, "Summer trip", null, 0, "2026-12-20T09:15:00Z");
const PAPERS = node(3, "Paperwork", null, 0, "2026-12-18T17:40:00Z");
const NOTE = node(10, "Directions.md", "text/markdown", 412, "2026-12-20T09:15:00Z");
const TICKETS = node(11, "Ferry tickets.pdf", "application/pdf", 184_320, "2026-12-12T18:02:00Z");
const PICTURES = ["Beach.jpg", "Harbour.mov", "IMG_4012.HEIC", "Sunset.jpg"].map((name, at) =>
  node(20 + at, name, name.endsWith("HEIC") ? "image/heic" : name.endsWith("mov") ? "video/quicktime" : "image/jpeg", 2_400_000 + at * 310_000, `2026-08-0${String(at + 2)}T14:20:00Z`),
);
const INSURANCE = node(12, "Letter 2026-11.pdf", "application/pdf", 96_256, "2026-11-28T08:30:00Z");
const MOVING = node(13, "Moving house.md", "text/markdown", 420, "2026-12-18T17:40:00Z");
const SCHOOL = node(14, "School trip.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", 48_640, "2026-12-15T12:00:00Z");
const BUDGET = node(15, "Household 2027.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", 14_336, "2026-12-19T18:20:00Z");
const CHILDREN = new Map([
  [HOME.id, [PAPERS, TRIP]],
  [TRIP.id, [NOTE, TICKETS, ...PICTURES]],
  [PAPERS.id, [INSURANCE, MOVING, SCHOOL, BUDGET]],
]);
const FAMILY = node(4, "", null, 0, "2026-12-01T10:00:00Z");
const MEDIA = { ...node(5, "Media", null, 0, "2026-12-01T10:00:00Z"), origin: "external" };
const SCANS = { ...node(6, "Old scans", null, 0, "2026-12-01T10:00:00Z"), origin: "external" };
CHILDREN.set(FAMILY.id, [MEDIA, SCANS]);
const NODES = [HOME, FAMILY, ...[...CHILDREN.values()].flat()];
const parent = (id: string) => NODES.find((n) => CHILDREN.get(n.id)?.some((child) => child.id === id));

const TEXT = `# To the holiday house

1. Leave the motorway at exit 14.
2. Turn left after the petrol station.
3. The key is with Mrs Example at number 7.

Ferry: 14:30, be there 45 minutes early.
`;

const PLAN = `# Moving house

Keys on **2 January** at 10:00. Van: [booking](https://vans.example/booking)

- [x] Read the meters
- [x] Order boxes
- [ ] Forward the post

| Room | Boxes |
| --- | ---: |
| Kitchen | 12 |
| Study | 8 |
`;

const SCHOOL_TEXT = {
  truncated: false,
  blocks: [
    { kind: "heading", level: 1, text: "Trip to the forest school" },
    { kind: "paragraph", text: "Dear parents, class 3b spends two days at the forest school. Please return the form by 8 January." },
    { kind: "heading", level: 2, text: "What to bring" },
    { kind: "item", level: 1, text: "Rubber boots and a rain jacket" },
    { kind: "item", level: 1, text: "Lunch for the first day" },
    { kind: "table", rows: [["Monday 18 January", "Bus leaves at 8:15"], ["Tuesday 19 January", "Back at 15:30"]] },
  ],
};

const BUDGET_TEXT = {
  truncated: false,
  blocks: [
    { kind: "heading", level: 1, text: "Every month" },
    {
      kind: "table",
      rows: [
        ["Item", "Cost", "Paid by", "Next payment"],
        ["Rent", "950", "Ada", "2027-01-04"],
        ["Power", "84.2", "Grace", "2027-01-15"],
        ["Music school", "62", "Ada", "2027-01-20"],
      ],
    },
    { kind: "heading", level: 1, text: "Once a year" },
    { kind: "table", rows: [["Item", "Cost"], ["Car insurance", "412.6"], ["Bicycle repair", "75"]] },
  ],
};

/** A drawn landscape: no real photo is in the guides. */
const landscape = (at: number): string => {
  const [sky, sun, far, near] = [
    ["#9fd0e6", "#fff3c4", "#3f8fae", "#ecd6a4"],
    ["#c5dbe8", "#ffffff", "#5b7f95", "#2f5b6e"],
    ["#b9d7ea", "#fdf0c8", "#8b9db0", "#4f7a5b"],
    ["#f3b27a", "#ffe2a0", "#8a4f6d", "#3d2f4f"],
  ][at]!;
  const ridge = at === 2 ? "M0 90L45 35L80 75L120 25L160 80V120H0Z" : "M0 68H160V120H0Z";
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 120" width="320" height="240"><rect width="160" height="120" fill="${sky}"/><circle cx="118" cy="${at === 3 ? "62" : "26"}" r="13" fill="${sun}"/><path d="${ridge}" fill="${far}"/><path d="M0 98Q60 82 160 100V120H0Z" fill="${near}"/></svg>`;
};

const MOUNT = {
  id: `stube:files:mount:${uuid(50)}`,
  config_id: "media",
  folder: MEDIA.id,
  state: "ready",
  held_removals: null,
  root_changed: false,
  last_scan_at: "2026-12-27T18:30:00Z",
  problem: null,
  entries: 1204,
  last_scan: { skipped_symlinks: 3, skipped_special: 0, skipped_other_filesystems: 0, skipped_invalid_names: 0, skipped_too_deep: 0 },
  background_reading: true,
};
const MOUNTS = [
  MOUNT,
  { ...MOUNT, id: `stube:files:mount:${uuid(51)}`, config_id: "scans", folder: SCANS.id, state: "unavailable", problem: "empty", entries: 318, last_scan: null },
];

/** The first page of a drawn letter, as the server makes it for a PDF. */
const firstPage = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 210 297" width="362" height="512"><rect width="210" height="297" fill="#fff"/><path d="M24 40H104" stroke="#1f5f7a" stroke-width="12"/><path d="M24 66H84M24 78H72" stroke="#8b9db0" stroke-width="5"/><path d="M24 112H186M24 126H186M24 140H178M24 154H186M24 168H128" stroke="#5c6670" stroke-width="5"/><path d="M24 196H186V244H24ZM24 220H186M96 196V244" fill="none" stroke="#1f5f7a" stroke-width="3"/></svg>`;

const page_ = (items: unknown[]) => ({ body: { items, next_cursor: null, state: "s1" } });

/** Whether the household also has a shared space, which only the guide on mounted folders shows. */
let mounted = false;
const files: Api = ({ path }) => {
  const { pathname, searchParams } = new URL(path, "http://stube.test");
  if (pathname === "/api/files/v1/spaces")
    return page_([
      { id: "sp_home", kind: "home", name: null, root: HOME.id, state: "s1" },
      ...(mounted ? [{ id: "sp_family", kind: "shared", name: "Family", root: FAMILY.id, state: "s1" }] : []),
    ]);
  if (pathname === "/api/files/v1/mounts") return page_(MOUNTS);
  if (pathname === "/api/files/v1/mounts/available")
    return page_(["media", "scans", "music-archive"].map((config_id) => ({ config_id, label: config_id, attached: config_id !== "music-archive" })));
  const [, kind, id, rest] = /^\/api\/files\/v1\/(nodes|folders|files)\/([^/]+)(?:\/(.+))?$/.exec(pathname) ?? [];
  const target = NODES.find((n) => n.id.endsWith(`:${id ?? ""}`));
  if (target && kind === "folders" && rest === "children") return page_(CHILDREN.get(target.id) ?? []);
  if (target && kind === "nodes" && rest === "path") {
    const above = [];
    for (let at = parent(target.id); at; at = parent(at.id)) above.unshift(at);
    return page_(above);
  }
  if (target && kind === "nodes" && !rest) return { body: target };
  if (target === TICKETS && rest === "content") return { type: "application/pdf", body: LETTER };
  if (target && rest === "content") return { type: "text/markdown", body: target === MOVING ? PLAN : TEXT, headers: { etag: '"3"' } };
  if (target === SCHOOL && rest === "text") return { body: SCHOOL_TEXT };
  if (target === BUDGET && rest === "text") return { body: BUDGET_TEXT };
  if (target && rest === "thumbnail") return { type: "image/svg+xml", body: target.media_type === "application/pdf" ? firstPage : landscape(PICTURES.indexOf(target)) };
  if (target && rest === "versions")
    return {
      body: {
        content_etag: '"3"',
        keeps_all: true,
        next_cursor: null,
        previous: null,
        current: { size: 412, saved_at: "2026-12-20T09:15:00Z", saved_by: SESSION.account_id },
        items: [
          // Grace wrote for an evening, and each save stays.
          ...[371, 352, 330, 301, 275].map((size, at) => ({
            version: 6 - at,
            size,
            saved_at: `2026-12-19T19:${String(25 - at * 5).padStart(2, "0")}:00Z`,
            replaced_at: at ? `2026-12-19T19:${String(30 - at * 5)}:00Z` : "2026-12-20T09:15:00Z",
            saved_by: GRACE,
          })),
          { version: 1, size: 240, saved_at: "2026-12-14T11:30:00Z", replaced_at: "2026-12-19T19:05:00Z", saved_by: SESSION.account_id },
        ],
      },
    };
  if (pathname === "/api/files/v1/search")
    return page_([
      {
        id: INSURANCE.id,
        type: "files/file",
        title: INSURANCE.name,
        mime: INSURANCE.media_type,
        updated_at: INSURANCE.modified_at,
        snippet: "… your household insurance renews on 1 February. The yearly premium is …",
        icon: "file",
        deep_link: "",
        score: 1,
      },
    ]);
  if (pathname === "/api/v1/shares" && `${searchParams.get("object")},${searchParams.get("objects")}`.includes(TRIP.id))
    return page_(
      [{ id: 41, subject: GRACE, role: "editor" }, { id: 42, subject: ADA, role: "viewer" }].map((grant) => ({
        ...grant,
        id: `stube:core:share:${uuid(grant.id)}`,
        object: TRIP,
        etag: '"1"',
      })),
    );
  if (pathname === "/api/v1/household/members") return page_(people);
  if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
  if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
  if (pathname === "/api/v1/authz/check") return { body: { allowed: true } };
  return pathname.startsWith("/api/") ? page_([]) : undefined;
};

const tasksApp = moduleHost("tasks");
const tasks: Api = ({ path }) => {
  const { pathname, searchParams } = new URL(path, "http://stube.test");
  if (searchParams.has("deleted")) return page_([]);
  if (pathname.endsWith("/deletions"))
    return page_([
      { id: "2", names: ["Book the campsite"], count: 1, restorable_until: "2027-01-29T10:00:00Z" },
      {
        id: "1",
        names: ["Buy tent pegs", "Renew the passport", "Fix the bike"],
        count: 4,
        restorable_until: "2027-01-24T10:00:00Z",
      },
    ]);
  if (pathname.endsWith("/lists"))
    return page_([
      { id: "shopping", name: "Shopping", legacy: "shopping", revision: 1, kind: "shared", seen_by: "household" },
      { id: "chores", name: "Chores", legacy: "chores", revision: 1, kind: "shared", seen_by: "household" },
      { id: "trip", name: "Summer trip", legacy: null, revision: 1, deletable: true, kind: "shared", seen_by: "household" },
      { id: "own", name: "Private", legacy: null, revision: 0, deletable: false, kind: "private", seen_by: "you" },
    ]);
  if (pathname.endsWith("/members")) return page_(people);
  if (pathname.endsWith("/shopping"))
    return page_([
      { id: "a", label: "Pack sunscreen", checked: false, revision: 1 },
      { id: "b", label: "Print the ferry tickets", checked: false, revision: 1 },
      { id: "c", label: "Ask Mrs Example for the key", checked: true, revision: 1 },
    ]);
  if (pathname.endsWith("/chores"))
    return page_([{ id: "d", title: "Water the plants", due_on: "2027-01-05", assignee: GRACE, revision: 1 }]);
  return tasksApp.asset(path);
};

const workflowsApp = moduleHost("workflows");
const workflowFields = { item: uuid(120), stock: uuid(121), minimum: uuid(122) };
const workflowTable = {
  id: uuid(123),
  title: "Pantry",
  revision: 1,
  role: "owner",
  fields: [
    { id: workflowFields.item, name: "Item", kind: "text" },
    { id: workflowFields.stock, name: "Stock", kind: "decimal" },
    { id: workflowFields.minimum, name: "Minimum", kind: "decimal" },
  ],
};
const workflowRow = {
  id: uuid(124),
  revision: 1,
  cells: {
    [workflowFields.item]: { kind: "text", value: "Milk" },
    [workflowFields.stock]: { kind: "decimal", value: "5" },
    [workflowFields.minimum]: { kind: "decimal", value: "2" },
  },
};
const workflowList = {
  id: uuid(125),
  name: "Shopping",
  revision: 1,
  legacy: null,
  kind: "shared",
  can_change: true,
  seen_by: "household",
  tasks: 0,
};
const workflowRule = {
  id: `stube:workflows:rule:${uuid(126)}`,
  revision: 2,
  enabled: true,
  available: true,
  label: "Milk",
  collection_id: `stube:tables:collection:${workflowTable.id}`,
  row_id: `stube:tables:record:${workflowRow.id}`,
  stock_field_id: `stube:tables:field:${workflowFields.stock}`,
  minimum_field_id: `stube:tables:field:${workflowFields.minimum}`,
  list_id: `stube:tasks:list:${workflowList.id}`,
};
const workflowRuns = [
  {
    id: `stube:workflows:run:${uuid(127)}`,
    rule_id: workflowRule.id,
    available: true,
    status: "failed",
    reason: "temporary_failure",
    uncertain: true,
    can_retry: true,
    created_at: "2027-01-01T10:05:00Z",
    updated_at: "2027-01-01T10:05:10Z",
  },
  {
    id: `stube:workflows:run:${uuid(128)}`,
    rule_id: workflowRule.id,
    available: true,
    status: "succeeded",
    reason: null,
    uncertain: false,
    can_retry: false,
    created_at: "2027-01-01T09:20:00Z",
    updated_at: "2027-01-01T09:20:05Z",
  },
];
const workflows: Api = ({ path }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === "/api/tables/v1/tables") return { body: { items: [workflowTable] } };
  if (pathname === `/api/tables/v1/tables/${workflowTable.id}/rows`)
    return { body: { items: [workflowRow], next_cursor: null } };
  if (pathname === "/api/tasks/v1/lists") return { body: { items: [workflowList], next_cursor: null } };
  if (pathname === "/api/workflows/v1/rules") return { body: { items: [workflowRule], next_cursor: null } };
  if (pathname === `/api/workflows/v1/rules/${uuid(126)}`) return { body: workflowRule };
  if (pathname === `/api/workflows/v1/rules/${uuid(126)}/runs`)
    return { body: { items: workflowRuns, next_cursor: null } };
  return workflowsApp.asset(path) ?? (pathname.startsWith("/api/") ? page_([]) : undefined);
};

/** Photos of two summer months, newest first. */
const photos = Array.from({ length: 15 }, (_, at) => {
  const day = new Date(Date.UTC(2026, 7, 9 - Math.floor(at / 4) * 6, 16 - (at % 4)));
  return { at, month: day.toISOString().slice(0, 7), taken: day.toISOString().slice(0, 19) };
});
const photosApp = moduleHost("photos");
const library: Api = ({ path }) => {
  const { pathname } = new URL(path, "http://stube.test");
  const months = [...new Set(photos.map((photo) => photo.month))];
  const [, month] = /\/timeline\/buckets\/([^/]+)$/.exec(pathname) ?? [];
  const [, id] = /\/assets\/([^/]+)\/thumbnail\//.exec(pathname) ?? [];
  if (pathname.endsWith("/timeline/buckets"))
    return {
      body: {
        buckets: months.map((key) => ({ key, count: photos.filter((photo) => photo.month === key).length, etag: `"${key}"` })),
      },
      headers: { etag: '"all"' },
    };
  if (month)
    return {
      body: {
        items: photos
          .filter((photo) => photo.month === month)
          .map((photo) => ({
            id: `stube:photos:asset:${uuid(100 + photo.at)}`,
            taken_local: photo.taken,
            w: 1600,
            h: 1200,
            kind: "photo",
            favourite: photo.at === 2,
            thumbhash: null,
            thumb_v: "1",
          })),
      },
      headers: { etag: `"${month}"` },
    };
  if (id) return { type: "image/svg+xml", body: landscape(Number("021331020321130"[Number(id.slice(-12)) - 100])) };
  return photosApp.asset(path) ?? (pathname.startsWith("/api/") ? page_([]) : undefined);
};

describe("the screens the guides show", () => {
  let browser: Browser;
  let backend: Backend;
  beforeAll(async () => {
    browser = await chromium.launch();
    backend = await startBackend({ hostPage: filesHostPage(), api: files });
  });
  afterAll(async () => {
    await browser?.close();
    await backend?.close();
  });

  const save = async (page: Page, name: string): Promise<void> => {
    if (!shots) return page.close();
    // A focused icon button keeps its tooltip open.
    if (!name.endsWith("search.png")) await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.mouse.move(0, 0);
    await page.screenshot({ path: join(shots, name), animations: "disabled" });
    await page.close();
  };
  const open = async (folders: string[] = [], size: Partial<typeof WIDE> = {}): Promise<Page> => {
    const { page } = await openFilesHost(browser, backend, { ...WIDE, ...size, timezoneId: "Europe/Berlin" });
    for (const name of folders) await option(page, name).dblclick();
    return page;
  };
  const option = (page: Page, name: string) => page.getByRole("option").filter({ hasText: name });

  it("files-member-sharing.md: the Sharing panel", async () => {
    const page = await open([], { height: 820 });
    await option(page, TRIP.name).click();
    await toolbar(page, "Details");
    await page.getByRole("combobox", { name: "Access for Grace" }).scrollIntoViewIfNeeded();
    await save(page, "files/sharing.png");
  });

  it("files-previews.md: pictures in the grid", async () => {
    const page = await open([TRIP.name], { width: 900, height: 540 });
    await page.getByRole("radio", { name: /grid/i }).or(page.getByRole("button", { name: /grid/i })).first().click();
    await page.locator("img").nth(PICTURES.length).waitFor();
    await save(page, "files/previews.png");
  });

  it("files-previews.md: an open iPhone photo", async () => {
    const page = await open([TRIP.name], { height: 480 });
    await option(page, "IMG_4012.HEIC").click();
    await page.keyboard.press("Space");
    await page.getByRole("img", { name: "IMG_4012.HEIC" }).last().waitFor();
    await save(page, "files/open-photo.png");
  });

  /** The page a guest gets for a view link to `shared`; only the redemption is made up. */
  const openLink = async (shared: typeof TRIP, size: typeof WIDE): Promise<Page> => {
    const page = await browser.newPage({ viewport: size, timezoneId: "Europe/Berlin" });
    await page.route("**/s/", (route) =>
      route.fulfill({ contentType: "text/html", body: readFileSync(join(SHELL_DIST, "share.html"), "utf8") }),
    );
    await page.route("**/api/v1/share-links/redeem", (route) =>
      route.fulfill({ json: { access_token: "synthetic", expires_in: 900, object: shared.id, role: "viewer" } }),
    );
    const bundle = JSON.parse(readFileSync(join(FILES_DIST, "stube-bundle.json"), "utf8")) as { entry: string; css: string[] };
    const at = (file: string): string => `/ui/modules/files/${file}`;
    await page.route("**/ui/link-entry/files", (route) =>
      route.fulfill({
        json: {
          build: "0.1.0",
          bundle: { ...bundle, entry: at(bundle.entry), css: bundle.css.map(at), runtime: "shared", backgrounds: [] },
        },
      }),
    );
    await page.goto(`${backend.origin}/s/#synthetic`);
    return page;
  };

  it("files-previews.md: an iPhone photo behind a view link", async () => {
    const photo = PICTURES.find((picture) => picture.name === "IMG_4012.HEIC")!;
    const phone = await openLink(photo, PHONE);
    await phone.getByRole("img", { name: photo.name }).waitFor();
    await save(phone, "files/shared-photo-phone.png");

    const desktop = await openLink(TRIP, { ...WIDE, height: 480 });
    await option(desktop, photo.name).dblclick();
    await desktop.getByRole("img", { name: photo.name }).waitFor();
    await save(desktop, "files/shared-photo.png");
  });

  it("files-previews.md: a PDF to read", async () => {
    const page = await open([TRIP.name], { height: 480 });
    await option(page, TICKETS.name).click();
    await page.keyboard.press("Space");
    await page.getByRole("region", { name: "Page 1 of 3" }).locator("canvas").waitFor();
    await save(page, "files/read-pdf.png");
  });

  it("files-previews.md: a note to read", async () => {
    const page = await open([PAPERS.name], { height: 480 });
    await option(page, MOVING.name).click();
    await page.keyboard.press("Space");
    await page.getByRole("textbox", { name: /^Text of/ }).waitFor();
    await save(page, "files/read-note.png");
  });

  it("files-previews.md: a letter to read", async () => {
    const page = await open([PAPERS.name], { height: 480 });
    await option(page, SCHOOL.name).click();
    await page.keyboard.press("Space");
    await page.getByRole("article").getByRole("heading", { name: "What to bring" }).waitFor();
    await page.getByText("Text only.").waitFor();
    await save(page, "files/read-letter.png");
  });

  it("files-previews.md: a spreadsheet to read", async () => {
    const page = await open([PAPERS.name], { height: 480 });
    await option(page, BUDGET.name).click();
    await page.keyboard.press("Space");
    await page.getByRole("table", { name: "Once a year" }).waitFor();
    await save(page, "files/read-spreadsheet.png");
  });

  it("files-previews.md: writing in a note on a phone", async () => {
    const page = await open([PAPERS.name], PHONE);
    await noteStore(page, MOVING.id.split(":").at(-1) ?? "", PLAN);
    await option(page, MOVING.name).click();
    await page.keyboard.press("Space");
    await page.getByRole("button", { name: "Share", exact: true }).waitFor();
    await page.getByRole("textbox", { name: /^Text of/ }).press("Control+End");
    await page.keyboard.type("- [ ] Return the keys");
    await page.getByText("Saved", { exact: true }).waitFor();
    await save(page, "files/note-phone.png");
  });

  it("files-previews.md: leaving a note that could not be saved", async () => {
    const page = await open([PAPERS.name], PHONE);
    await page.route("**/api/v1/uploads", (route) =>
      route.fulfill({
        status: 507,
        contentType: "application/problem+json",
        json: { type: "urn:stube:problem:insufficient-storage", title: "Insufficient storage", status: 507 },
      }),
    );
    await option(page, MOVING.name).click();
    await page.keyboard.press("Space");
    await page.getByRole("textbox", { name: /^Text of/ }).press("Control+End");
    await page.keyboard.type("- [ ] Return the keys");
    await page.getByRole("button", { name: "Close preview" }).click();
    await page.getByRole("button", { name: "Leave without saving" }).waitFor();
    await save(page, "files/note-leave.png");
  });

  const mounts = async (size: typeof WIDE): Promise<{ page: Page; close: () => Promise<void> }> => {
    mounted = true;
    const own = await startBackend({ hostPage: filesHostPage({ route: "/mounts" }), api: files });
    const { page } = await openFilesHost(browser, own, { ...size, timezoneId: "Europe/Berlin" });
    await page.getByText("1,204 items").waitFor();
    return {
      page,
      close: async () => {
        mounted = false;
        await own.close();
      },
    };
  };

  it("files-mounts.md: the Mounts page", async () => {
    const { page, close } = await mounts({ ...WIDE, height: 730 });
    try {
      await page.getByRole("button", { name: "Check again: Old scans" }).waitFor();
      await save(page, "files/mounts.png");
    } finally {
      await close();
    }
  });

  it("files-mounts.md: the question before detaching on a phone", async () => {
    const { page, close } = await mounts({ width: 390, height: 640 });
    try {
      await page.getByRole("button", { name: "Detach: Media" }).click();
      const dialog = page.getByRole("dialog", { name: "Detach Media?" });
      await dialog.getByText("The files on the disk stay as they are.").waitFor();
      await save(page, "files/mount-detach-phone.png");
    } finally {
      await close();
    }
  });

  it("files-mounts.md: attaching on a phone", async () => {
    const { page, close } = await mounts({ width: 390, height: 700 });
    try {
      await page.getByRole("button", { name: "Attach: Music archive" }).click();
      const dialog = page.getByRole("dialog", { name: "Attach Music archive" });
      await dialog.getByRole("button", { name: "Family" }).click();
      await dialog.getByText("Everyone who can open Family sees these files.").waitFor();
      await save(page, "files/mount-attach-phone.png");
    } finally {
      await close();
    }
  });

  it("files-mounts.md: how far Photos is with mounted folders", async () => {
    const mounted = { total: 1204, waiting: 1084, waits_for_room: false };
    const reading: Api = (call) =>
      call.path.endsWith("/photos/v1/status") ? { body: { intelligence: null, mounted } } : library(call);
    const { page, close } = await openModule(photosApp.page, reading, WIDE);
    try {
      await page.getByText("Photos has read 120 of 1,204 photos").waitFor();
      await page.getByRole("listbox", { name: "Photo timeline" }).locator("img").nth(8).waitFor();
      await save(page, "files/mount-photos-progress.png");
    } finally {
      await close();
    }
  });

  it("files-search.md: a hit inside a PDF", async () => {
    const page = await open([], { height: 360 });
    await toolbar(page, "Search files");
    await page.getByRole("searchbox", { name: "Search files" }).fill("insurance");
    await page.getByText(/renews on 1 February/).waitFor();
    await save(page, "files/search.png");
  });

  it("paper-letters.md: a letter of two pages on a phone", async () => {
    const page = await open([], { ...PHONE, height: 760 });
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("menuitem", { name: "Add paperwork" }).click();
    await page.locator("input[type=file][accept^=image]").setInputFiles(await letterPhotos(page));
    await page.getByText("Page 2", { exact: true }).waitFor();
    await page.getByRole("textbox", { name: "Name" }).fill("Water bill 2026.pdf");
    await page.getByText("Only you can see what's in here").waitFor();
    await save(page, "files/add-paperwork-phone.png");
  });

  it("paper-letters.md: the paperwork of a year on a phone", async () => {
    const page = await open([], { ...PHONE, height: 700 });
    const bills = [
      ["Electricity November.pdf", "Stadtwerke", "2026-11-03", 8420],
      ["Dentist.pdf", "Dr. Example", "2026-06-30", 14600],
      ["Water bill 2026.pdf", "Waterworks", "2026-02-14", 23310],
    ].map(([name, supplier, document_date, amount_minor], n) => ({
      id: `stube:files:file:0190aa00-0000-7000-8000-00000000090${String(n)}`,
      kind: "file",
      name,
      version: 1,
      paperwork: { supplier, document_date, amount_minor, currency: "EUR" },
    }));
    await page.route("**/api/v1/search?*", (route) =>
      route.fulfill({
        json: {
          items: bills.map(({ id }) => ({ id })),
          facets: [{ key: "paperwork_year", values: [{ value: "2026", count: 3 }] }],
          facets_exact: true,
          next_cursor: null,
        },
      }),
    );
    await page.route("**/api/files/v1/nodes/stat", (route) => route.fulfill({ json: { items: bills, not_found: [] } }));
    await page.getByRole("button", { name: "More" }).click();
    await page.getByRole("menuitem", { name: "Paperwork", exact: true }).click();
    await page.getByRole("combobox", { name: "Year" }).click();
    await page.getByRole("option", { name: "2026" }).click();
    await page.getByText("€233.10").filter({ visible: true }).waitFor();
    await save(page, "files/paperwork-list-phone.png");
  });

  /** Files with three letters that nobody described yet. */
  const openUndescribed = async (size: Partial<typeof WIDE>): Promise<Page> => {
    const page = await open([], size);
    const none = { supplier: null, document_date: null, amount_minor: null, currency: null };
    const letters = ["Scan 14.pdf", "Scan 15.pdf", "School letter.pdf"].map((name, n) => ({
      ...node(910 + n, name, "application/pdf", 1024, "2026-12-01T10:00:00Z"),
      paperwork: none,
    }));
    const facets = [{ key: "paperwork_details", values: [{ value: "none", count: letters.length }] }];
    await page.route("**/api/v1/search?*", (route) =>
      route.fulfill({ json: { items: letters.map(({ id }) => ({ id })), facets, facets_exact: true, next_cursor: null } }),
    );
    await page.route("**/api/files/v1/nodes/stat", (route) => route.fulfill({ json: { items: letters, not_found: [] } }));
    const suggested = { supplier: "Example Power Ltd", document_date: "2026-12-03", amount_minor: 9310, currency: "EUR" };
    await page.route("**/nodes/*/paperwork", (route) =>
      route.fulfill({ json: { paperwork: none, etag: '"1"', can_edit: true, suggested } }),
    );
    await page.route(`**/files/${uuid(910)}/content*`, (route) =>
      route.fulfill({ contentType: "application/pdf", body: Buffer.from(BILL) }),
    );
    return page;
  };

  it("paper-letters.md: the letters without details", async () => {
    const page = await openUndescribed({ width: 1100, height: 440 });
    await page.getByRole("button", { name: "Paperwork", exact: true }).click();
    await page.getByRole("checkbox", { name: "Without details" }).click();
    await page.getByRole("button", { name: "Add details to Scan 14.pdf" }).waitFor();
    await save(page, "files/paperwork-without-details.png");
  });

  it("paper-letters.md: details of a letter on a phone", async () => {
    const page = await openUndescribed({ ...PHONE, height: 844 });
    await page.getByRole("button", { name: "More" }).click();
    await page.getByRole("menuitem", { name: "Paperwork", exact: true }).click();
    await page.getByRole("button", { name: "Add details to Scan 14.pdf" }).filter({ visible: true }).click();
    await page.getByRole("button", { name: "Show the letter" }).click();
    await page.getByText(/^Page 1 of/).waitFor();
    await page.locator(".sheet canvas").first().waitFor();
    await save(page, "files/paperwork-details-phone.png");
  });

  it("offline-directions.md: the note editor", async () => {
    const page = await open([TRIP.name]);
    await option(page, NOTE.name).click();
    await toolbar(page, "Edit note");
    await page.getByRole("textbox", { name: /^Text of/ }).waitFor();
    await save(page, "files/note.png");
  });

  it("offline-directions.md: earlier versions", async () => {
    const page = await open([TRIP.name]);
    await option(page, NOTE.name).click();
    await toolbar(page, "Details");
    const show = page.getByRole("button", { name: /^Show/ }).first();
    // Details draws its rows again when more about the file arrives, and scrolling to a row that is gone fails.
    await expect.poll(() => show.scrollIntoViewIfNeeded().then(() => true, () => false)).toBe(true);
    await save(page, "files/versions.png");
  });

  it("offline-directions.md: New note on a phone", async () => {
    const page = await open([TRIP.name], PHONE);
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("menuitem", { name: "New note" }).waitFor();
    await save(page, "files/new-note-phone.png");
  });

  const openModule = async (hostPage: string, api: Api, size: typeof WIDE): Promise<{ page: Page; close: () => Promise<void> }> => {
    const own = await startBackend({ hostPage, api });
    const { page } = await openFilesHost(browser, own, size);
    return { page, close: () => own.close() };
  };

  it("household-tasks.md: a list", async () => {
    const { page, close } = await openModule(tasksApp.page, tasks, WIDE);
    try {
      await page.getByRole("button", { name: "Summer trip" }).click();
      await page.getByText("Water the plants").waitFor();
      await save(page, "tasks/list.png");
    } finally {
      await close();
    }
  });

  it("household-tasks.md: a new list", async () => {
    const { page, close } = await openModule(tasksApp.page, tasks, { ...WIDE, height: 480 });
    try {
      await page.getByRole("button", { name: "New list" }).click();
      await page.getByLabel("List name").fill("Move house");
      await page.getByRole("radio", { name: "Only you" }).waitFor();
      await save(page, "tasks/new-list.png");
    } finally {
      await close();
    }
  });

  it("household-tasks.md: a pasted shopping list", async () => {
    const { page, close } = await openModule(tasksApp.page, tasks, { ...WIDE, height: 480 });
    try {
      await page.getByRole("button", { name: "Shopping" }).click();
      const field = page.getByRole("textbox", { name: "Task" });
      await field.click();
      await field.evaluate((input) => {
        const clipboardData = new DataTransfer();
        clipboardData.setData("text/plain", "- Milk\n- Bread\n- Apples\n- Coffee\n- Washing powder");
        input.dispatchEvent(
          new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }),
        );
      });
      await page.getByRole("button", { name: "Add 5 tasks" }).waitFor();
      await save(page, "tasks/paste.png");
    } finally {
      await close();
    }
  });

  it("household-tasks.md: moving a task into Private", async () => {
    const { page, close } = await openModule(tasksApp.page, tasks, { ...WIDE, height: 480 });
    try {
      await page.getByRole("button", { name: "Summer trip" }).click();
      await page.getByRole("button", { name: "Edit Water the plants" }).click();
      await page.getByRole("button", { name: "Move to …" }).click();
      await page.getByRole("menuitem", { name: "Private" }).click();
      await page.getByRole("dialog").getByText("Only you will see it.").waitFor();
      await save(page, "tasks/move.png");
    } finally {
      await close();
    }
  });

  it("household-tasks.md: what was deleted from a list", async () => {
    const { page, close } = await openModule(tasksApp.page, tasks, { ...WIDE, height: 480 });
    try {
      await page.getByRole("button", { name: "Summer trip" }).click();
      await page.getByRole("button", { name: "More actions" }).click();
      await page.getByRole("menuitem", { name: "Recently deleted" }).click();
      await page.getByRole("button", { name: "Restore 4 completed tasks" }).waitFor();
      await save(page, "tasks/recently-deleted.png");
    } finally {
      await close();
    }
  });

  it("household-tasks.md: the list picker on a phone", async () => {
    const { page, close } = await openModule(tasksApp.page, tasks, PHONE);
    try {
      await page.getByRole("combobox", { name: "Lists" }).click();
      await page.getByRole("option", { name: "Summer trip" }).click();
      await page.getByText("Water the plants").waitFor();
      await save(page, "tasks/list-phone.png");
    } finally {
      await close();
    }
  });

  it("workflows.md: the editor's review", async () => {
    const { page, close } = await openModule(workflowsApp.page, workflows, { ...WIDE, height: 780 });
    try {
      await page.getByRole("button", { name: "New rule" }).click();
      await page.getByRole("heading", { name: "Set up a rule" }).waitFor();
      await page.getByRole("radio", { name: "Pantry" }).check();
      await page.getByRole("combobox", { name: "Row" }).click();
      await page.getByRole("option", { name: "Milk", exact: true }).click();
      await page.getByRole("combobox", { name: "Stock field" }).click();
      await page.getByRole("option", { name: "Stock", exact: true }).click();
      await page.getByRole("combobox", { name: "Minimum field" }).click();
      await page.getByRole("option", { name: "Minimum", exact: true }).click();
      await page.getByRole("radio", { name: "Shopping" }).check();
      await page.getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)").waitFor();
      await page.getByText("Milk is added to Shopping.").waitFor();
      await page.getByText("Nothing is added now.").waitFor();
      await save(page, "workflows/editor.png");
    } finally {
      await close();
    }
  });

  it("workflows.md: the run history", async () => {
    const { page, close } = await openModule(workflowsApp.page, workflows, { ...WIDE, height: 460 });
    try {
      await page.getByRole("button", { name: "More actions for Milk" }).click();
      await page.getByRole("menuitem", { name: "History" }).click();
      await page.getByRole("heading", { name: "History" }).waitFor();
      await page.getByText("Did not work because of a temporary problem.").waitFor();
      await page.getByText("Added to the list.").waitFor();
      await page.getByRole("button", { name: "Try again" }).waitFor();
      await save(page, "workflows/history.png");
    } finally {
      await close();
    }
  });

  it("README.md: the photo library", async () => {
    const { page, close } = await openModule(photosApp.page, library, WIDE);
    try {
      await page.getByRole("listbox", { name: "Photo timeline" }).locator("img").nth(8).waitFor();
      await save(page, "photos/library-web.png");
    } finally {
      await close();
    }
  });
});
