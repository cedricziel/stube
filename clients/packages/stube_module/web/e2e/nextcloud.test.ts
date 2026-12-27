import { chromium } from "playwright";
import { expect, it } from "vitest";
import { SESSION, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";

// Deflated ZIP with Holiday/One.txt containing "abc" and a name Files refuses, "Holiday/ Two.txt".
const archive = Buffer.from(
  "UEsDBBQAAAAIAAAAIQDCQSQ1BQAAAAMAAAAPAAAASG9saWRheS9PbmUudHh0S0xKBgBQSwMEFAAAAAgAAAAhAIspkH0EAAAAAgAAABAAAABIb2xpZGF5LyBUd28udHh0S0kFAFBLAQIUAxQAAAAIAAAAIQDCQSQ1BQAAAAMAAAAPAAAAAAAAAAAAAACAAQAAAABIb2xpZGF5L09uZS50eHRQSwECFAMUAAAACAAAACEAiymQfQQAAAACAAAAEAAAAAAAAAAAAAAAgAEyAAAASG9saWRheS8gVHdvLnR4dFBLBQYAAAAAAgACAHsAAABkAAAAAAA=",
  "base64",
);

it("copies a local ZIP inside the verified Files host", async () => {
  const home = {
    id: "stube:files:folder:0190aa00-0000-7000-8000-000000000001",
    kind: "folder",
    size: null,
    name: "Home",
    origin: "managed",
    available: true,
    modified_at: "2025-01-01T00:00:00Z",
  };
  const dest = {
    ...home,
    id: "stube:files:folder:0190aa00-0000-7000-8000-000000000002",
    name: "Holiday trial",
    parent: home.id,
  };
  const item = {
    ...home,
    id: "stube:files:file:0190aa00-0000-7000-8000-000000000003",
    kind: "file",
    name: "One.txt",
    parent: dest.id,
    size: 3,
    blake3: "",
  };
  let interrupted = false;
  const server = await startBackend({
    hostPage: filesHostPage(),
    api: ({ path, body, headers }) => {
      if (path === "/api/v1/me/session") return { body: SESSION };
      if (path === "/api/files/v1/spaces")
        return { body: { items: [{ id: "home", kind: "home", root: home.id }] } };
      if (path.endsWith("/path")) return { body: { items: [] } };
      if (path.includes("/nodes/"))
        return {
          body: [home, dest, item].find((n) => path.includes(n.id.slice(-36))),
          headers: { "Stube-Private-Home": "true" },
        };
      if (path.includes("/children?"))
        return {
          body: {
            items: path.includes(home.id.slice(-36)) ? [dest] : [item],
            state: "s1",
            next_cursor: null,
          },
        };
      if (path === "/api/files/v1/folders") return { body: dest, status: 201 };
      if (path === "/api/v1/uploads") {
        item.blake3 = String(headers["stube-blake3"]);
        return { headers: { location: "/api/v1/uploads/one" }, status: 201 };
      }
      if (path === "/api/v1/uploads/one") return { body: { blake3: item.blake3 }, status: 201 };
      if (path === "/api/files/v1/files") {
        item.modified_at = (JSON.parse(body) as { modified_at: string }).modified_at;
        if (!interrupted) {
          interrupted = true;
          return { status: 503 };
        }
        return { body: item, status: 201 };
      }
      return undefined;
    },
  });
  const browser = await chromium.launch();
  try {
    const { page, errors, posted } = await openFilesHost(browser, server, {
      width: 390,
      height: 844,
      hasTouch: true,
    });
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    async function select() {
      await button("More").tap();
      await page.getByText("Preview Nextcloud folder", { exact: true }).tap();
      const [chooser] = await Promise.all([page.waitForEvent("filechooser"), button("Choose ZIP").tap()]);
      await chooser.setFiles({ name: "Holiday.zip", mimeType: "application/zip", buffer: archive });
      await page.getByText("Holiday", { exact: true }).waitFor();
    }
    await select();
    // The list's permission check is a POST that sends nothing from the archive.
    expect(server.requests.some((r) => r.method === "POST" && r.path !== "/api/v1/authz/check")).toBe(false);
    await button("Copy to private Home").tap();
    await button("Retry copy").waitFor();
    // A large folder has hundreds of rows: folded, they leave Stop and Retry in view.
    const row = page.getByRole("listitem").filter({ hasText: "One.txt" });
    expect(await row.isVisible()).toBe(false);
    await page.getByText("Progress by item").tap();
    await row.waitFor();
    // What was left out has its own name, not a place at the end of those rows.
    const excluded = page.getByText("Two.txt — unsupported name or depth");
    expect(await excluded.isVisible()).toBe(false);
    await page.getByText("Excluded (1)", { exact: true }).last().tap();
    await excluded.waitFor();
    await page.reload();
    await select();
    await button("Copy to private Home").tap();
    await button("Resume copy").tap();
    await button("Open in Files").waitFor();
    expect(server.requests.filter((r) => r.method === "PATCH").map((r) => r.body)).toEqual(["abc"]);
    const creates = server.requests.filter((r) => r.method === "POST" && r.path.startsWith("/api/files/"));
    expect(creates).toHaveLength(3);
    const keys = creates.slice(1).map((r) => r.headers["idempotency-key"]);
    expect(keys[0]).toBeTruthy();
    expect(keys[0]).toEqual(keys[1]);
    for (const request of creates)
      expect(JSON.parse(request.body)).toMatchObject({ private_home_only: true });
    expect(posted.some((m) => m.method === "session.verify")).toBe(true);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await server.close();
  }
});
