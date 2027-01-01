import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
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

function open(api: Record<string, unknown>, item = REPORT) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      ...folder(DOCS, [item], [node(HOME, "")]),
      ...api,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

/** Selects the item and opens its details; answers the Sharing section. */
async function sharingOf(el: HTMLElement, item = REPORT): Promise<HTMLElement> {
  const row = await waitFor(() => {
    const found = el.querySelector<HTMLElement>(`[data-node="${item.id}"]`);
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
  it.each([
    [REPORT, 200],
    [node(folderId(6), "Trips"), 200],
    [REPORT, 403],
    [node(folderId(6), "Revoked"), 403],
    [REPORT, 404],
    [REPORT, 412],
  ] as const)("files_member_role ($0.name, $1)", async (item, status) => {
    const revoked = status === 403 && item.kind === "folder";
    const target = encodeURIComponent(item.id);
    const member = {
      ...shareItem({
        id: SHARE,
        object: objectDto(item.id, `files/${item.kind}`, item.name),
        subject: GRACE,
        role: "viewer",
        created_by: GRACE,
      }),
      etag: '"1"',
      expires_at: "2030-01-01T00:00:00Z",
    };
    let items = [member];
    const edits: unknown[] = [];
    const { el, ctx } = open(
      {
        "POST /api/v1/authz/check": { allowed: true },
        "GET /api/v1/household/members": {
          items: [{ id: GRACE, display_name: "Grace", role: "member" }],
          next_cursor: null,
        },
        [`GET /api/v1/shares?object=${target}&limit=200`]: () =>
          revoked && edits.length > 0
            ? problem(403, "urn:stube:problem:forbidden")
            : Response.json({ items, next_cursor: null }),
        [`GET /api/v1/share-links?object=${target}&limit=200`]: {
          items: [],
          next_cursor: null,
        },
        [`PATCH /api/v1/shares/${SHARE}`]: async (request: Request) => {
          edits.push([request.headers.get("if-match"), await request.json()]);
          if (status === 404) items = [];
          if (status !== 200) {
            const type =
              status === 404
                ? "not-found"
                : status === 412
                  ? "precondition-failed"
                  : "forbidden";
            return problem(status, `urn:stube:problem:${type}`);
          }
          items = [{ ...member, role: "editor", etag: '"2"' }];
          return Response.json(items[0]);
        },
      },
      item,
    );
    const panel = within(await sharingOf(el, item));
    const role = await panel.findByRole("combobox", {
      name: "Access for Grace",
    });
    fireEvent.click(role);
    expect(
      panel.getAllByRole("option").map((o) => o.textContent.trim()),
    ).toEqual(["Can view", "Can edit"]);
    fireEvent.click(panel.getByRole("option", { name: "Can edit" }));
    await waitFor(() => {
      expect(
        ctx.calls.api.filter((call) =>
          call.startsWith("GET /api/v1/shares?object="),
        ),
      ).toHaveLength(2);
    });
    expect(edits).toEqual([['"1"', { role: "editor" }]]);
    expect(ctx.calls.api).not.toContain("POST /api/v1/shares");
    await waitFor(() => {
      if (revoked) {
        expect(panel.getByText(/Only people who can share/)).toBeTruthy();
        expect(panel.queryByText("Grace")).toBeNull();
        expect(panel.queryByRole("combobox")).toBeNull();
        expect(panel.queryByRole("button")).toBeNull();
      } else if (status === 404) expect(role.isConnected).toBe(false);
      else
        expect(role.textContent).toContain(
          status === 200 ? "Can edit" : "Can view",
        );
    });
  });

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
      expect(sharing.textContent).toMatch(/View link\s*Just made · Expires/);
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
      "GET /api/v1/household/members": {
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
      expect(button(sharing, "Remove access for Grace")).toBeDefined();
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
      "GET /api/v1/household/members": {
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
      "GET /api/v1/household/members": {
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
    expect(button(sharing, "Remove access for Grace")).toBeUndefined();

    release?.();
    await waitFor(() => {
      expect(button(sharing, "Remove access for Grace")).toBeDefined();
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

it("owner creates and revokes a request across folders", async () => {
  const existing = linkItem({
    id: LINK,
    object: objectDto(HOME, "files/folder", "Home"),
    role: "uploader",
    expires_at: "2027-01-03T00:00:00Z",
    created_by: GRACE,
  });
  let created: unknown;
  let finish!: () => void;
  const delayed = new Promise<void>((resolve) => {
    finish = resolve;
  });
  const revoke = vi.fn(() => new Response(null, { status: 204 }));
  const { el } = open({
    "GET /api/v1/share-links?mine=true&limit=200": {
      items: [existing, { ...existing, id: LINK.slice(0, -1) + "2" }],
      next_cursor: null,
    },
    "POST /api/v1/share-links": async (request: Request) => {
      created = await request.json();
      await delayed;
      return Response.json({
        ...existing,
        id: LINK + "1",
        object: objectDto(DOCS.id, "files/folder", "Docs"),
        url: "https://stube.test/s/#secret",
      });
    },
    [`DELETE /api/v1/share-links/${LINK}`]: revoke,
  });
  const click = async (name: string) => {
    const target = await waitFor(() => {
      const found = button(document.body, name);
      if (!found || found.disabled) throw new Error("Missing " + name);
      return found;
    });
    fireEvent.click(target);
  };
  await waitFor(() => {
    expect(el.querySelector("[data-node]")).toBeTruthy();
  });
  await click("Upload");
  await click("File requests");
  await waitFor(() => {
    expect(document.querySelector("dialog[open]")?.textContent).toContain(
      "Each file can be up to 100 MB.",
    );
  });
  await click("Create upload link");
  await waitFor(() => {
    expect(created).toMatchObject({
      role: "uploader",
      object: DOCS.id,
      expires_at: expect.any(String) as unknown,
    });
  });
  expect(button(document.body, "Done")?.disabled).toBe(true);
  const cancel = new Event("cancel", { cancelable: true });
  button(document.body, "Done")?.closest("dialog")?.dispatchEvent(cancel);
  expect(cancel.defaultPrevented).toBe(true);
  finish();
  await waitFor(() => {
    expect(
      document.querySelector<HTMLInputElement>("input[readonly]")?.value,
    ).toBe("https://stube.test/s/#secret");
  });
  expect(
    button(document.body, "Revoke request 00000062 for Home"),
  ).toBeTruthy();
  await click("Revoke request 00000061 for Home");
  await waitFor(() => {
    expect(revoke).toHaveBeenCalledOnce();
  });
  await waitFor(() => {
    expect(
      button(document.body, "Revoke request 00000061 for Home"),
    ).toBeUndefined();
  });
});

it("a failed list stays visibly incomplete after creating and revoking a request", async () => {
  const { el } = open({
    "GET /api/v1/share-links?mine=true&limit=200": () =>
      new Response(null, { status: 503 }),
    "POST /api/v1/share-links": {
      id: LINK,
      role: "uploader",
      object: objectDto(DOCS.id, "files/folder", "Docs"),
      url: "https://stube.test/s/#secret",
    },
    [`DELETE /api/v1/share-links/${LINK}`]: () =>
      new Response(null, { status: 204 }),
  });
  await waitFor(() => {
    expect(el.querySelector("[data-node]")).toBeTruthy();
  });
  for (const name of [
    "Upload",
    "File requests",
    "Create upload link",
    "Revoke request 00000061 for Docs",
  ]) {
    const target = await waitFor(() => {
      const found = button(document.body, name);
      if (!found || found.disabled) throw new Error("Missing " + name);
      return found;
    });
    fireEvent.click(target);
  }
  await waitFor(() => {
    expect(document.body.textContent).toContain("Request revoked.");
  });
  expect(document.body.textContent).toContain(
    "Could not load earlier requests.",
  );
  expect(document.body.textContent).not.toContain("No active requests.");
});
