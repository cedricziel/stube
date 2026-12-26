import { page } from "vitest/browser";
import { expect, it, vi } from "vitest";
import { mount } from "../../src/index.ts";
import { blake3Hex } from "../../src/blake3.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  node,
  fileId,
  folderId,
  nodePath,
  childrenPath,
  problem,
} from "../../test/fixtures.ts";

const button = (name: string) => page.getByRole("button", { name, exact: true });

async function trial(
  mode: "ok" | "shared" | "lost" | "mismatch" | "unsupported" | "switch" | "deleted" | "patch",
) {
  const parent = await navigator.storage.getDirectory();
  const root = await parent.getDirectoryHandle(crypto.randomUUID(), {
    create: true,
  });
  const handle = await root.getFileHandle("Image.txt", { create: true });
  const writer = await handle.createWritable();
  await writer.write("abc");
  await writer.close();
  if (mode === "deleted") await root.getDirectoryHandle("Empty", { create: true });
  const file = await handle.getFile();
  const hash = await blake3Hex(file);
  const home = node(HOME, "");
  const dest = { ...node(folderId(42), "Trial"), parent: HOME };
  const item = {
    ...node(fileId(8), file.name, {
      size: file.size,
      modified_at: new Date(file.lastModified).toISOString(),
      blake3: hash,
    }),
    parent: dest.id,
  };
  const checked = (data: unknown) =>
    Response.json(data, {
      headers: mode === "unsupported" ? {} : { "Stube-Private-Home": "true" },
    });
  const keys: (string | null)[] = [];
  const creates: unknown[] = [];
  let checks = 0;
  let uploads = 0;
  const starts: (string | null)[] = [];
  const ctx = filesContext({
    session: { accountId: "account", householdId: "family" },
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      "GET /api/v1/me/session": {
        account_id: "account",
        household_id: mode === "switch" ? "other" : "family",
      },
      ...folder(home, [dest]),
      ...folder(dest, [mode === "mismatch" ? { ...item, blake3: "bad" } : item]),
      [nodePath(HOME) + "?private_home_only=true"]: () => checked(home),
      [nodePath(dest.id) + "?private_home_only=true"]: () =>
        ++checks > 1 && mode === "shared" ? problem(403, "urn:stube:problem:forbidden") : checked(dest),
      [nodePath(item.id) + "?private_home_only=true"]: () => checked(item),
      "POST /api/files/v1/folders": async (r: Request) => {
        creates.push(await r.json());
        return Response.json(dest);
      },
      "POST /api/v1/uploads": (request: Request) => {
        starts.push(request.headers.get("Idempotency-Key"));
        const headers = { location: "/api/v1/uploads/session" };
        return uploads
          ? Response.json({ blake3: hash }, { status: 201, headers: { ...headers, "Upload-Complete": "?1" } })
          : new Response(null, { status: 201, headers });
      },
      "PATCH /api/v1/uploads/session": async (r: Request) => {
        uploads++;
        if (mode === "patch" && uploads === 1) throw new TypeError("disconnected");
        expect(await r.text()).toBe("abc");
        return Response.json({ blake3: hash }, { status: 201 });
      },
      "POST /api/files/v1/files": async (r: Request) => {
        keys.push(r.headers.get("Idempotency-Key"));
        creates.push(await r.json());
        if (mode === "lost" && keys.length === 1) throw new TypeError("disconnected");
        return Response.json(item);
      },
    },
  });
  vi.stubGlobal("showDirectoryPicker", vi.fn().mockResolvedValue(root));
  const el = document.createElement("div");
  document.body.append(el);
  const app = mount(el, ctx);
  try {
    await button("Upload").click();
    await page.getByText("Preview Nextcloud folder").click();
    await button("Choose folder").click();
    await page.getByRole("textbox", { name: "New folder in Home" }).fill("Trial");
    if (mode === "deleted") await root.removeEntry("Empty");
    expect(creates).toEqual([]);
    await button("Copy to private Home").click();
    if (mode === "lost" || mode === "patch") {
      await button("Retry copy").click();
      await expect.element(button("Open in Files")).toBeVisible();
      const replay = mode === "patch" ? starts : keys;
      expect(replay[0]).toBeTruthy();
      expect(replay).toEqual([replay[0], replay[0]]);
      expect(uploads).toBe(1);
    } else if (mode === "ok") {
      await expect.element(button("Open in Files")).toBeVisible();
      expect(creates).toEqual([
        { name: "Trial", parent: HOME, private_home_only: true },
        {
          name: file.name,
          parent: dest.id,
          private_home_only: true,
          blob: hash,
          on_conflict: "fail",
          modified_at: item.modified_at,
        },
      ]);
      expect(ctx.calls.api).toContain(childrenPath(dest.id));
      expect(await (await handle.getFile()).text()).toBe("abc");
    } else {
      await expect.element(page.getByRole("alert")).toBeVisible();
      if (mode !== "shared" && mode !== "mismatch") expect(creates).toEqual([]);
      if (mode !== "mismatch") expect(uploads).toBe(0);
      await expect.element(button("Open in Files")).not.toBeInTheDocument();
    }
  } finally {
    await app.unmount();
    el.remove();
    vi.unstubAllGlobals();
    await parent.removeEntry(root.name, { recursive: true });
  }
}

it("confirms private copy", () => trial("ok"));
it("stops after sharing", () => trial("shared"));
it("retries a lost reply", () => trial("lost"));
it("rejects a listing mismatch", () => trial("mismatch"));
it("requires explicit server privacy confirmation", () => trial("unsupported"));
it("stops if another tab switched household", () => trial("switch"));
it("stops if an empty folder disappeared", () => trial("deleted"));
it("recovers a lost upload completion", () => trial("patch"));
