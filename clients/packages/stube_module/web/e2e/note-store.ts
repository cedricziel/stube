import type { Page } from "playwright";

/** Lets `page` read and save one note, as the server does: over the version that was read only. */
export async function noteStore(page: Page, uuid: string, text: string) {
  const note = { text, version: 1, saves: 0 };
  let sent = "";
  await page.route("**/api/v1/authz/check", (route) => route.fulfill({ json: { allowed: true } }));
  await page.route("**/api/v1/uploads", (route) =>
    route.fulfill({ status: 201, headers: { location: "/api/v1/uploads/one" } }),
  );
  await page.route("**/api/v1/uploads/one", (route) => {
    sent = route.request().postDataBuffer()?.toString("utf8") ?? "";
    return route.fulfill({ status: 201, json: { blake3: "0".repeat(64) } });
  });
  await page.route(`**/files/${uuid}/content*`, (route) => {
    const request = route.request();
    const etag = (): string => `"${String(note.version)}"`;
    if (request.method() === "GET")
      return route.fulfill({ body: note.text, contentType: "text/markdown", headers: { etag: etag() } });
    if (request.headers()["if-match"] !== etag())
      return route.fulfill({
        status: 412,
        contentType: "application/problem+json",
        json: { type: "urn:stube:problem:precondition-failed", title: "Precondition failed", status: 412 },
      });
    Object.assign(note, { text: sent, version: note.version + 1, saves: note.saves + 1 });
    return route.fulfill({ json: { id: `stube:files:file:${uuid}`, kind: "file", name: "Note.md" }, headers: { etag: etag() } });
  });
  return note;
}
