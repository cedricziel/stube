import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  linkItem,
  node,
  objectDto,
  problem,
  shareItem,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");
const REPORT = node(fileId(51), "report.pdf");
const LINK = "stube:core:link:0190aa00-0000-7000-8000-000000000061";
const GRACE = "stube:core:account:0190aa00-0000-7000-8000-000000000009";
const SHARE = "stube:core:share:0190aa00-0000-7000-8000-000000000071";
const object = encodeURIComponent(REPORT.id);
const REPORT_OBJECT = objectDto(REPORT.id, "files/file", "report.pdf");

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.useRealTimers();
});

function open(api: Record<string, unknown>) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      ...folder(DOCS, [REPORT], [node(HOME, "")]),
      ...api,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

/** Selects the report and opens its details; answers the Sharing section. */
async function sharingOf(el: HTMLElement): Promise<HTMLElement> {
  const row = await waitFor(() => {
    const found = el.querySelector<HTMLElement>(`[data-node="${REPORT.id}"]`);
    if (!found) throw new Error("no row");
    return found;
  });
  fireEvent.click(row);
  const details = el.querySelector<HTMLElement>('button[aria-label="Details"]');
  if (!details) throw new Error("no Details button");
  fireEvent.click(details);
  return waitFor(() => {
    const found = el.querySelector<HTMLElement>("section[aria-label=Sharing]");
    if (!found?.querySelector("[data-ready]"))
      throw new Error("no sharing yet");
    return found;
  });
}

const button = (
  root: HTMLElement,
  name: string,
): HTMLButtonElement | undefined =>
  [...root.querySelectorAll("button")].find(
    (b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === name,
  );

describe("Sharing", () => {
  it("create_link_shows_url_once", async () => {
    let created = null as { expires_at?: string } | null;
    const link = linkItem({
      id: LINK,
      object: REPORT_OBJECT,
      role: "viewer",
      expires_at: "2026-12-13T12:00:00Z",
      created_by: GRACE,
    });
    const { el } = open({
      "POST /api/v1/authz/check": { allowed: true },
      [`GET /api/v1/shares?object=${object}&limit=200`]: {
        items: [
          shareItem({
            id: SHARE,
            object: REPORT_OBJECT,
            subject: GRACE,
            role: "editor",
            created_by: GRACE,
          }),
        ],
        next_cursor: null,
      },
      [`GET /api/v1/share-links?object=${object}&limit=200`]: () =>
        Response.json({ items: created ? [link] : [], next_cursor: null }),
      "POST /api/v1/share-links": async (request: Request) => {
        created = (await request.json()) as { expires_at?: string };
        return Response.json(
          { ...link, url: "https://stube.example/s/#tok3n", token: "tok3n" },
          { status: 201 },
        );
      },
    });
    const sharing = await sharingOf(el);
    const create = button(sharing, "Create link");
    if (!create) throw new Error("no Create link");
    fireEvent.click(create);

    const field = await waitFor(() => {
      const found = sharing.querySelector<HTMLInputElement>("input[readonly]");
      if (!found) throw new Error("no link field");
      return found;
    });
    expect(field.value).toBe("https://stube.example/s/#tok3n");
    expect(button(sharing, "Copy link")).toBeDefined();
    expect(created).toMatchObject({ object: REPORT.id, role: "viewer" });
    const days =
      (Date.parse(String(created?.expires_at)) - Date.now()) / 86_400_000;
    expect(Math.round(days)).toBe(7);
    // The list shows the link with its expiry, and it can be revoked.
    await waitFor(() => {
      expect(sharing.textContent).toMatch(/View link\s*Expires/);
    });
    expect(button(sharing, "Revoke link")).toBeDefined();

    // Shown once: close the details and open them again, and the URL is gone.
    fireEvent.click(button(el, "Close details") ?? el);
    const again = await sharingOf(el);
    expect(again.querySelector("input[readonly]")).toBeNull();
    expect(again.textContent).toMatch(/View link\s*Expires/);
  });

  it("share_with_member_grants_the_role", async () => {
    let shared: unknown = null;
    const { el } = open({
      "POST /api/v1/authz/check": { allowed: true },
      [`GET /api/v1/shares?object=${object}&limit=200`]: () =>
        Response.json({
          items: shared
            ? [
                shareItem({
                  id: SHARE,
                  object: REPORT_OBJECT,
                  subject: GRACE,
                  role: "viewer",
                  created_by: GRACE,
                }),
              ]
            : [],
          next_cursor: null,
        }),
      [`GET /api/v1/share-links?object=${object}&limit=200`]: {
        items: [],
        next_cursor: null,
      },
      "GET /api/v1/household/members?limit=200": {
        items: [{ id: GRACE, display_name: "Grace", role: "member" }],
        next_cursor: null,
      },
      "POST /api/v1/shares": async (request: Request) => {
        shared = await request.json();
        return Response.json(
          shareItem({
            id: SHARE,
            object: REPORT_OBJECT,
            subject: GRACE,
            role: "viewer",
            created_by: GRACE,
          }),
          { status: 201 },
        );
      },
    });
    const sharing = await sharingOf(el);
    const share = await waitFor(() => {
      const found = button(sharing, "Share");
      if (!found) throw new Error("no Share button");
      return found;
    });
    // Grace is the only other member, so she is picked already.
    fireEvent.click(share);
    await waitFor(() => {
      expect(shared).toEqual({
        object: REPORT.id,
        subject: GRACE,
        role: "viewer",
      });
    });
    await waitFor(() => {
      expect(button(sharing, "Remove access")).toBeDefined();
    });
  });

  it("grant_failure_shows_the_problem_detail", async () => {
    const { el, ctx } = open({
      "POST /api/v1/authz/check": { allowed: true },
      [`GET /api/v1/shares?object=${object}&limit=200`]: {
        items: [],
        next_cursor: null,
      },
      [`GET /api/v1/share-links?object=${object}&limit=200`]: {
        items: [],
        next_cursor: null,
      },
      "GET /api/v1/household/members?limit=200": {
        items: [{ id: GRACE, display_name: "Grace", role: "member" }],
        next_cursor: null,
      },
      "POST /api/v1/shares": problem(
        403,
        "urn:stube:problem:forbidden",
        "Forbidden",
        { detail: "Only the space's owner shares its folders." },
      ),
    });
    const sharing = await sharingOf(el);
    const share = await waitFor(() => {
      const found = button(sharing, "Share");
      if (!found) throw new Error("no Share button");
      return found;
    });
    fireEvent.click(share);
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "The item could not be shared: Forbidden — Only the space's owner shares its folders.",
      );
    });
  });

  it("share_stays_pending_until_the_list_refreshes", async () => {
    let granted = false;
    let release: (() => void) | undefined;
    const gate = new Promise<void>((resolve) => {
      release = () => {
        resolve();
      };
    });
    let reads = 0;
    const { el } = open({
      "POST /api/v1/authz/check": { allowed: true },
      // The panel's own first read answers at once; the refresh after the grant waits.
      [`GET /api/v1/shares?object=${object}&limit=200`]: async () => {
        reads += 1;
        if (reads > 1) await gate;
        return Response.json({
          items: granted
            ? [
                shareItem({
                  id: SHARE,
                  object: REPORT_OBJECT,
                  subject: GRACE,
                  role: "viewer",
                  created_by: GRACE,
                }),
              ]
            : [],
          next_cursor: null,
        });
      },
      [`GET /api/v1/share-links?object=${object}&limit=200`]: {
        items: [],
        next_cursor: null,
      },
      "GET /api/v1/household/members?limit=200": {
        items: [{ id: GRACE, display_name: "Grace", role: "member" }],
        next_cursor: null,
      },
      "POST /api/v1/shares": () => {
        granted = true;
        return Response.json(
          shareItem({
            id: SHARE,
            object: REPORT_OBJECT,
            subject: GRACE,
            role: "viewer",
            created_by: GRACE,
          }),
          { status: 201 },
        );
      },
    });
    const sharing = await sharingOf(el);
    const share = await waitFor(() => {
      const found = button(sharing, "Share");
      if (!found) throw new Error("no Share button");
      return found;
    });
    fireEvent.click(share);

    // The grant is posted; while the list is on its way the button stays busy, so a second
    // click cannot share twice.
    await waitFor(() => {
      expect(granted).toBe(true);
    });
    // A macrotask later the POST's answer has settled; the refresh is still on its way.
    await new Promise((resolve) => {
      setTimeout(resolve, 0);
    });
    expect(reads).toBe(2);
    expect(share.getAttribute("aria-busy")).toBe("true");
    expect(button(sharing, "Remove access")).toBeUndefined();

    release?.();
    await waitFor(() => {
      expect(button(sharing, "Remove access")).toBeDefined();
    });
    // Grace has a share now, so she is no longer offered.
    expect(button(sharing, "Share")).toBeUndefined();
  });

  it("share_actions_hidden_without_share_permission", async () => {
    const { el } = open({
      "POST /api/v1/authz/check": { allowed: false },
      [`GET /api/v1/shares?object=${object}&limit=200`]: problem(
        403,
        "urn:stube:problem:forbidden",
        "Forbidden",
      ),
      [`GET /api/v1/share-links?object=${object}&limit=200`]: problem(
        403,
        "urn:stube:problem:forbidden",
        "Forbidden",
      ),
    });
    const sharing = await sharingOf(el);
    expect(button(sharing, "Create link")).toBeUndefined();
    expect(sharing.querySelector("button")).toBeNull();
    expect(sharing.textContent).toContain(
      "Only people who can share this item see who has access.",
    );
  });
});
