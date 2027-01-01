import {
  BlobReader,
  BlobWriter,
  ZipWriter,
} from "@zip.js/zip.js/index-native.js";
import { page, userEvent } from "vitest/browser";
import { expect, it, vi } from "vitest";
import { mount } from "../../test/mount.ts";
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

const button = (name: string) =>
  page.getByRole("button", { name, exact: true });

async function trial(
  mode:
    | "app"
    | "app-denied"
    | "ok"
    | "shared"
    | "lost"
    | "mismatch"
    | "unsupported"
    | "switch"
    | "deleted"
    | "patch"
    | "restart"
    | "revoked"
    | "other"
    | "changed"
    | "corrupt"
    | "busy",
) {
  const parent = await navigator.storage.getDirectory();
  const root = await parent.getDirectoryHandle(crypto.randomUUID(), {
    create: true,
  });
  const handle = await root.getFileHandle("Image.txt", { create: true });
  const writer = await handle.createWritable();
  await writer.write("abc");
  await writer.close();
  if (mode === "deleted")
    await root.getDirectoryHandle("Empty", { create: true });
  const file = await handle.getFile();
  const hash = await blake3Hex(file);
  const inApp = mode === "app" || mode === "app-denied";
  const home = node(HOME, "");
  const dest = { ...node(folderId(42), "Trial"), parent: HOME };
  const item = {
    ...node(fileId(8), file.name, {
      size: file.size,
      modified_at: new Date(
        inApp ? Date.UTC(2025, 0, 1) : file.lastModified,
      ).toISOString(),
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
  let reopened = false;
  let checks = 0;
  let uploads = 0;
  const starts: (string | null)[] = [];
  const ctx = filesContext({
    session: { accountId: "account", householdId: "family" },
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      "GET /api/v1/me/session": () =>
        Response.json({
          account_id: reopened && mode === "other" ? "another" : "account",
          household_id: mode === "switch" ? "other" : "family",
        }),
      ...folder(home, [dest]),
      ...folder(dest, [
        mode === "mismatch" ? { ...item, blake3: "bad" } : item,
      ]),
      [nodePath(HOME) + "?private_home_only=true"]: () =>
        reopened && mode === "other"
          ? problem(403, "urn:stube:problem:forbidden")
          : checked(home),
      [nodePath(dest.id) + "?private_home_only=true"]: () =>
        (++checks > 1 && (mode === "shared" || mode === "app-denied")) ||
        (reopened && mode === "revoked")
          ? problem(403, "urn:stube:problem:forbidden")
          : checked(dest),
      [nodePath(item.id) + "?private_home_only=true"]: () => checked(item),
      "POST /api/files/v1/folders": async (r: Request) => {
        creates.push(await r.json());
        return Response.json(dest);
      },
      "POST /api/v1/uploads": (request: Request) => {
        starts.push(request.headers.get("Idempotency-Key"));
        const headers = { location: "/api/v1/uploads/session" };
        return uploads
          ? Response.json(
              { blake3: hash },
              { status: 201, headers: { ...headers, "Upload-Complete": "?1" } },
            )
          : new Response(null, { status: 201, headers });
      },
      "PATCH /api/v1/uploads/session": async (r: Request) => {
        uploads++;
        if (mode === "patch" && uploads === 1)
          throw new TypeError("disconnected");
        expect(await r.text()).toBe("abc");
        return Response.json({ blake3: hash }, { status: 201 });
      },
      "POST /api/files/v1/files": async (r: Request) => {
        keys.push(r.headers.get("Idempotency-Key"));
        creates.push(await r.json());
        if (
          [
            "lost",
            "restart",
            "revoked",
            "other",
            "changed",
            "corrupt",
            "busy",
          ].includes(mode) &&
          keys.length === 1
        )
          throw new TypeError("disconnected");
        return Response.json(item);
      },
    },
  });
  vi.stubGlobal(
    "showDirectoryPicker",
    inApp ? undefined : vi.fn().mockResolvedValue(root),
  );
  const el = document.createElement("div");
  document.body.append(el);
  let app = mount(el, ctx);
  async function select() {
    await button("More").click();
    await page.getByText("Preview Nextcloud folder").click();
    if (inApp) {
      const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
      await zip.add("Holiday/Image.txt", new BlobReader(file), {
        lastModDate: new Date(item.modified_at),
      });
      await expect.element(button("Choose ZIP")).toBeVisible();
      const input = el.querySelector<HTMLInputElement>(
        "dialog input[type=file]",
      );
      if (!input) throw new Error("Missing file picker");
      await userEvent.upload(
        input,
        new File([await zip.close()], "Holiday.zip", {
          type: "application/zip",
        }),
      );
      await expect
        .element(page.getByText("Holiday", { exact: true }))
        .toBeVisible();
    } else await button("Choose folder").click();
    await page
      .getByRole("textbox", { name: "New folder in Home" })
      .fill("Trial");
  }
  try {
    await select();
    if (mode === "deleted") await root.removeEntry("Empty");
    expect(creates).toEqual([]);
    await button("Copy to private Home").click();
    if (
      ["restart", "revoked", "other", "changed", "corrupt", "busy"].includes(
        mode,
      )
    ) {
      await expect.element(button("Retry copy")).toBeVisible();
      await app.unmount();
      reopened = true;
      const saved = JSON.stringify(localStorage);
      expect(saved).not.toContain("Image.txt");
      expect(saved).not.toContain(root.name);
      app = mount(
        el,
        mode === "other"
          ? { ...ctx, session: { ...ctx.session, accountId: "another" } }
          : ctx,
      );
      const key =
        Object.keys(localStorage).find((k) =>
          k.startsWith("stube.files.trial."),
        ) ?? "";
      if (mode === "corrupt") {
        const record = JSON.parse(localStorage.getItem(key) ?? "") as {
          rows: { blob?: string }[];
        };
        for (const row of record.rows) delete row.blob;
        localStorage.setItem(key, JSON.stringify(record));
      }
      if (mode === "changed")
        vi.spyOn(FileSystemFileHandle.prototype, "getFile").mockResolvedValue(
          new File(["xyz"], file.name, { lastModified: file.lastModified }),
        );
      await select();
      if (mode === "busy") {
        await navigator.locks.request(key, async () => {
          await button("Copy to private Home").click();
          await expect.element(page.getByRole("alert")).toBeVisible();
          expect(keys).toHaveLength(1);
        });
        return;
      }
      await button("Copy to private Home").click();
      if (mode === "other") {
        await expect.element(page.getByRole("alert")).toBeVisible();
        await expect.element(button("Resume copy")).not.toBeInTheDocument();
        return;
      }
      if (mode === "restart") {
        await expect.element(button("Resume copy")).toBeVisible();
        await navigator.locks.request(key, async () => {
          await button("Forget progress").click();
          await expect.element(page.getByRole("alert")).toBeVisible();
          await expect.element(button("Resume copy")).toBeVisible();
          await expect.element(button("Retry copy")).not.toBeInTheDocument();
        });
      }
      await button("Resume copy").click();
      if (mode === "revoked" || mode === "changed" || mode === "corrupt") {
        await expect.element(page.getByRole("alert")).toBeVisible();
        expect(starts).toHaveLength(1);
        expect(keys).toHaveLength(1);
        await button("Forget progress").click();
        await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
      } else {
        await expect.element(button("Open in Files")).toBeVisible();
        expect(keys).toEqual([keys[0], keys[0]]);
      }
      expect(uploads).toBe(1);
      expect(
        Object.keys(localStorage).filter((key) =>
          key.startsWith("stube.files.trial."),
        ),
      ).toHaveLength(0);
    } else if (mode === "lost" || mode === "patch") {
      await button("Retry copy").click();
      await expect.element(button("Open in Files")).toBeVisible();
      const replay = mode === "patch" ? starts : keys;
      expect(replay[0]).toBeTruthy();
      expect(replay).toEqual([replay[0], replay[0]]);
      expect(uploads).toBe(1);
    } else if (mode === "ok" || mode === "app") {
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
      // The copy is looked up by its name, so a long folder is not read for each file.
      expect(ctx.calls.api).toContain(
        childrenPath(dest.id).replace("&limit", `&name=${file.name}&limit`),
      );
      expect(await (await handle.getFile()).text()).toBe("abc");
    } else {
      await expect.element(page.getByRole("alert")).toBeVisible();
      if (mode !== "shared" && mode !== "app-denied" && mode !== "mismatch")
        expect(creates).toEqual([]);
      if (mode !== "mismatch") expect(uploads).toBe(0);
      await expect.element(button("Open in Files")).not.toBeInTheDocument();
    }
  } finally {
    await app.unmount();
    el.remove();
    for (const key of Object.keys(localStorage))
      if (key.startsWith("stube.files.trial.")) localStorage.removeItem(key);
    vi.restoreAllMocks();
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
it("resumes after browser restart", () => trial("restart"));
it("another account cannot resume", () => trial("other"));
it("revocation stops restart and forgetting leaves the copy", () =>
  trial("revoked"));
it("refuses a record missing its upload digest", () => trial("corrupt"));
it("rejects changed bytes with identical size and date", () =>
  trial("changed"));
it("respects another tab copying to the same destination", () => trial("busy"));
it("previews in app and verifies the copy", () => trial("app"));
it("revocation stops transfer in app", () => trial("app-denied"));
