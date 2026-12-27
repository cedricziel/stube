import { chromium } from "playwright";
import { expect, it } from "vitest";
import { startBackend, SESSION } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";

it("reviews a scan on the touch host without sending the image, key or words", async () => {
  const local = "0190aa00-0000-7000-8000-000000000001";
  const root = "stube:files:folder:" + local;
  const backend = await startBackend({
    hostPage: filesHostPage(),
    api: ({ path }) => {
      if (path === "/api/files/v1/spaces")
        return {
          body: {
            items: [
              { id: "sp_home", kind: "home", name: null, root, state: "s1" },
            ],
          },
        };
      if (path === `/api/files/v1/nodes/${local}`)
        return {
          body: {
            id: root,
            kind: "folder",
            name: "Home",
            size: null,
            media_type: null,
            modified_at: "2026-11-30T10:00:00Z",
            modified_by: SESSION.account_id,
            version: 1,
            origin: "managed",
            blake3: null,
            available: true,
          },
        };
      if (
        path.startsWith(`/api/files/v1/folders/${local}/children`) ||
        path === `/api/files/v1/nodes/${local}/path`
      )
        return { body: { items: [], next_cursor: null, state: "s1" } };
      return undefined;
    },
  });
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, {
      width: 390,
      height: 844,
      hasTouch: true,
    });
    const button = (name: string) =>
      page.getByRole("button", { name, exact: true });
    await button("More").tap();
    await page.getByText("Private bills", { exact: true }).tap();
    const requests: string[] = [];
    page.context().on("request", (request) => {
      requests.push(request.url());
    });
    const firstPost = posted.length;
    await page.getByLabel("Bill key").setInputFiles({
      name: "private.key",
      mimeType: "text/plain",
      buffer: Buffer.from("synthetic-key"),
    });
    await button("Import scan").tap();
    const image = await page.evaluate(() => {
      const canvas = document.createElement("canvas");
      canvas.width = 800;
      canvas.height = 250;
      const pen = canvas.getContext("2d")!;
      pen.fillStyle = "white";
      pen.fillRect(0, 0, 800, 250);
      pen.fillStyle = "black";
      pen.font = "48px sans-serif";
      pen.fillText("Meter service charge", 50, 120);
      return canvas.toDataURL().split(",")[1]!;
    });
    await page.getByLabel("Bill photo").setInputFiles({
      name: "private.png",
      mimeType: "image/png",
      buffer: Buffer.from(image, "base64"),
    });
    expect(
      backend.requests.some((r) => r.path.includes("recognize.worker")),
    ).toBe(false);
    await button("Recognize on this device").tap();
    await button("Review on this device").tap();
    expect(await page.getByLabel("Supplier").inputValue()).toBe(
      "Meter service charge",
    );
    await page.getByLabel("Supplier").fill("Grid Co");
    await button("Back").tap();
    // The list asks whether it may say who sees the folder; those checks name it and nothing else.
    const sent = backend.requests.filter((r) => r.method !== "GET");
    expect(sent.filter((r) => r.path !== "/api/v1/authz/check")).toEqual([]);
    for (const check of sent)
      expect(Object.keys(JSON.parse(check.body) as object).sort()).toEqual(["object", "permission"]);
    expect(posted.slice(firstPost)).toEqual([]);
    expect(requests).toHaveLength(1);
    const worker = new URL(requests[0]!);
    expect(worker.origin).toBe(backend.origin);
    expect(worker.pathname).toMatch(
      /^\/ui\/modules\/files\/assets\/recognize\.worker-[\w-]+\.js$/u,
    );
    expect(worker.search).toBe("");
    expect(page.url()).toBe(backend.origin + "/__host");
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
