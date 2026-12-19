import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import {
  type Answer,
  type Api,
  type Backend,
  FILES_DIST,
  SESSION,
  SHELL_DIST,
  startBackend,
} from "./backend.ts";
import {
  type AppAnswers,
  type Posted,
  filesHostPage,
  openFilesHost,
} from "./files-host.ts";

// The mobile app hands Files a share it already uploaded (mobile-apps 26.2, files design D28):
// the real built Files bundle runs on the real `host.js`, the page takes the claims with
// `uploads.take`, and "Save here" creates each file from its blob without sending a byte.

const COMPACT = { width: 390, height: 844 };

const id = (kind: string, n: number): string =>
  `stube:files:${kind}:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const local = (globalId: string): string => globalId.split(":").at(-1)!;

const folder = (nodeId: string, name: string) => ({
  id: nodeId,
  kind: "folder",
  name,
  size: null,
  media_type: null,
  modified_at: "2026-11-30T10:00:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
});

const HOME = folder(id("folder", 1), "Home");
const REPORTS = folder(id("folder", 2), "Reports");

const HOUR = 3_600_000;
const CLAIM = {
  name: "Annual report.pdf",
  type: "application/pdf",
  blake3: "a".repeat(64),
  size: 52_428,
  claimExpiresAt: new Date(Date.now() + 24 * HOUR).toISOString(),
};
const OTHER = {
  ...CLAIM,
  name: "Receipt.pdf",
  blake3: "b".repeat(64),
  size: 1_024,
};
const ENDED = {
  ...CLAIM,
  name: "Old scan.pdf",
  blake3: "c".repeat(64),
  claimExpiresAt: new Date(Date.now() - HOUR).toISOString(),
};

/** The share the app's page announces: the claims are not in its configuration or a URL. */
const PENDING = { kind: "share", uploads: "pending" };

/** A household that remembers the files created from a claim and the requests that sent bytes. */
function household(
  create: () => Answer = () => ({ status: 201, body: { id: id("file", 99) } }),
) {
  const created: { body: Record<string, unknown>; key: string | undefined }[] =
    [];
  const api: Api = ({ method, path, body, headers }) => {
    const { pathname } = new URL(path, "http://stube.test");
    if (pathname === "/api/files/v1/spaces")
      return {
        body: {
          items: [
            {
              id: "sp_home",
              kind: "home",
              name: null,
              root: HOME.id,
              state: "s1",
            },
          ],
        },
      };
    const node = /^\/api\/files\/v1\/nodes\/([^/]+)$/.exec(pathname);
    if (node)
      return [HOME, REPORTS].find((n) => local(n.id) === node[1])
        ? { body: [HOME, REPORTS].find((n) => local(n.id) === node[1]) }
        : undefined;
    const children = /^\/api\/files\/v1\/folders\/([^/]+)\/children$/.exec(
      pathname,
    );
    if (children)
      return {
        body: {
          items: local(HOME.id) === children[1] ? [REPORTS] : [],
          next_cursor: null,
          state: "s1",
        },
      };
    if (pathname === "/api/v1/authz/check") return { body: { allowed: true } };
    if (method === "POST" && pathname === "/api/files/v1/files") {
      created.push({
        body: JSON.parse(body) as Record<string, unknown>,
        key: headers["idempotency-key"] as string | undefined,
      });
      return create();
    }
    if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
    if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
    return pathname.startsWith("/api/")
      ? { body: { items: [], next_cursor: null } }
      : undefined;
  };
  return { api, created };
}

/**
 * What the app does for `uploads.take`: it hands the claims over once, and only to a page whose
 * session it already verified; any other ask is denied.
 */
function app(answer: { claims: unknown[] } | { error: string }): AppAnswers {
  let taken = false;
  return (message, before) => {
    if (message.method !== "uploads.take") return undefined;
    const verified = before.some((m) => m.method === "session.verify");
    if (!verified || taken) return { error: { code: "denied", message: "no" } };
    taken = true;
    return "claims" in answer
      ? { result: { uploads: answer.claims } }
      : { error: { code: answer.error, message: "no" } };
  };
}

let browser: Browser;
let backend: Backend | undefined;
let page: Page | undefined;
let posted: Posted[];

beforeAll(async () => {
  if (
    !existsSync(join(SHELL_DIST, "importmap.json")) ||
    !existsSync(join(FILES_DIST, "stube-bundle.json"))
  )
    throw new Error(
      "The shell and the Files bundle are not built: run `make web` first",
    );
  browser = await chromium.launch();
});

afterEach(async () => {
  await page?.close();
  await backend?.close();
  page = undefined;
  backend = undefined;
});

afterAll(async () => {
  await browser?.close();
});

/** Opens `/save` the way the app does, with `answer` as what the app hands over. */
async function openSave(
  answer: { claims: unknown[] } | { error: string },
  options: { api?: Api; contractVersion?: string } = {},
): Promise<void> {
  backend = await startBackend({
    hostPage: filesHostPage({
      route: "/save",
      intent: PENDING,
      contractVersion: options.contractVersion,
    }),
    api: options.api ?? household().api,
  });
  ({ page, posted } = await openFilesHost(
    browser,
    backend,
    COMPACT,
    app(answer),
  ));
}

const sentMethods = (): string[] => posted.map((m) => m.method);
const bundleRequests = (): string[] =>
  backend!.requests
    .filter((r) => /^\/ui\/modules\/files\/.+\.js$/.test(r.path))
    .map((r) => r.path);
const filesApiRequests = (): string[] =>
  backend!.requests
    .filter((r) => r.path.startsWith("/api/"))
    .map((r) => r.path);

async function chooseReports(): Promise<void> {
  const here = page!.getByRole("status").filter({ hasText: "Home" });
  await here.first().waitFor();
  await page!.getByRole("button", { name: "Reports" }).click();
  await page!.getByText("Home / Reports", { exact: true }).waitFor();
}

describe("Saving a share the app already uploaded, in the real Files bundle on host.js", () => {
  it("claimed_pdf_is_saved_to_the_chosen_folder_with_no_bytes_uploaded", async () => {
    const world = household();
    await openSave({ claims: [CLAIM, OTHER] }, { api: world.api });

    await page!
      .getByText("Annual report.pdf and Receipt.pdf", { exact: false })
      .waitFor();
    await chooseReports();
    await page!.getByRole("button", { name: "Save here" }).click();
    await page!.getByText("2 files saved to Reports.").waitFor();

    // The handoff: the page was verified, then took the claims once.
    expect(sentMethods().indexOf("session.verify")).toBeLessThan(
      sentMethods().indexOf("uploads.take"),
    );
    expect(sentMethods().filter((m) => m === "uploads.take")).toHaveLength(1);
    // Each file is created from its blob in the chosen folder, and nothing else is sent.
    expect(world.created.map((c) => c.body)).toEqual([
      {
        parent: REPORTS.id,
        name: CLAIM.name,
        blob: CLAIM.blake3,
        media_type: "application/pdf",
        on_conflict: "rename",
      },
      {
        parent: REPORTS.id,
        name: OTHER.name,
        blob: OTHER.blake3,
        media_type: "application/pdf",
        on_conflict: "rename",
      },
    ]);
    expect(
      world.created.every((c) => typeof c.key === "string" && c.key !== ""),
    ).toBe(true);
    expect(
      backend!.requests.filter((r) => r.path.startsWith("/api/v1/uploads")),
    ).toEqual([]);
    expect(
      backend!.requests.filter(
        (r) => r.method === "PATCH" || r.method === "PUT",
      ),
    ).toEqual([]);
    // The claims are neither in a URL nor in the page's configuration.
    expect(JSON.stringify(backend!.requests.map((r) => r.path))).not.toContain(
      CLAIM.blake3,
    );
    expect(filesHostPage({ route: "/save", intent: PENDING })).not.toContain(
      CLAIM.blake3,
    );
  });

  it("a_claim_that_ended_is_left_out_and_the_others_are_saved", async () => {
    const world = household();
    await openSave({ claims: [ENDED, CLAIM] }, { api: world.api });

    await page!
      .getByText(
        "1 shared file expired. Share it to Files again from the other app.",
      )
      .waitFor();
    await chooseReports();
    await page!.getByRole("button", { name: "Save here" }).click();
    await page!.getByText("1 file saved to Reports.").waitFor();

    expect(world.created.map((c) => c.body["name"])).toEqual([CLAIM.name]);
  });

  it("only_ended_claims_leave_nothing_to_save_and_send_nothing", async () => {
    const world = household();
    await openSave({ claims: [ENDED] }, { api: world.api });

    await page!.getByText("Nothing left to save").waitFor();
    await page!
      .getByRole("button", { name: "Save here" })
      .waitFor({ state: "detached" });
    expect(world.created).toEqual([]);
  });

  it("a_claim_the_server_does_not_know_says_to_share_again_without_a_retry", async () => {
    const world = household(() => ({
      status: 404,
      type: "application/problem+json",
      body: {
        type: "urn:stube:problem:not-found",
        title: "Not found",
        status: 404,
      },
    }));
    await openSave({ claims: [CLAIM] }, { api: world.api });

    await chooseReports();
    await page!.getByRole("button", { name: "Save here" }).click();
    await page!
      .getByText(
        "The shared file is no longer available. Share it to Files again.",
      )
      .waitFor();

    expect(
      await page!.getByRole("button", { name: /Try .* again/ }).count(),
    ).toBe(0);
    expect(world.created).toHaveLength(1);
  });

  it.each([
    ["denied", "uploads-denied"],
    ["stale", "uploads-stale"],
  ])(
    "a_%s_handoff_fails_the_mount_before_the_bundle_runs",
    async (code, failure) => {
      const world = household();
      await openSave({ error: code }, { api: world.api });

      await expect
        .poll(() =>
          posted
            .filter((m) => m.method === "failed")
            .map((m) => m.args["code"]),
        )
        .toEqual([failure]);
      expect(sentMethods()).not.toContain("ready");
      expect(bundleRequests()).toEqual([]);
      expect(filesApiRequests()).toEqual([]);
      expect(await page!.getByText("Save to Files").count()).toBe(0);
      expect(world.created).toEqual([]);
    },
  );

  it("a_reloaded_page_is_not_handed_the_claims_again", async () => {
    const world = household();
    await openSave({ claims: [CLAIM] }, { api: world.api });
    await page!.getByText(CLAIM.name, { exact: false }).waitFor();

    await page!.reload();

    await expect
      .poll(() =>
        posted.filter((m) => m.method === "failed").map((m) => m.args["code"]),
      )
      .toEqual(["uploads-denied"]);
    expect(sentMethods().filter((m) => m === "uploads.take")).toHaveLength(2);
  });

  it("a_host_that_speaks_an_older_contract_is_told_to_update_and_runs_nothing", async () => {
    await openSave({ claims: [CLAIM] }, { contractVersion: "1.2.0" });

    await expect
      .poll(() =>
        posted.filter((m) => m.method === "failed").map((m) => m.args["code"]),
      )
      .toEqual(["needs-newer-app"]);
    expect(sentMethods()).not.toContain("uploads.take");
    expect(bundleRequests()).toEqual([]);
  });
});
