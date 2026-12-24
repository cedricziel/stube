import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  filesContext,
  fileId,
  node,
  folder,
  problem,
} from "./fixtures.ts";
import { axeViolations } from "./axe.ts";

let cleanup: (() => unknown) | undefined;
afterEach(async () => {
  await cleanup?.();
  document.body.replaceChildren();
});

async function details(failure?: "stale" | "lost" | "revoked" | "empty") {
  const file = node(fileId(32), "Budget.txt");
  const ctx = filesContext({
    api: { ...SPACES, ...folder(node(HOME, ""), [file]) },
  });
  const path = `/api/files/v1/files/${pathId(file.id)}/versions`;
  const writes: [string, string | null, string | null][] = [];
  let version = 1;
  let empty = failure === "empty";
  const fetch = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = (url, init) => {
    if (!url.startsWith(path)) return fetch(url, init);
    if (empty) {
      empty = false;
      return Promise.resolve(
        Response.json({ content_etag: '"1"', previous: null }),
      );
    }
    if (init?.method === "POST") {
      const headers = new Headers(init.headers);
      writes.push([
        url,
        headers.get("if-match"),
        headers.get("idempotency-key"),
      ]);
      version++;
      if (failure === "lost" && writes.length === 1)
        return Promise.reject(new TypeError("Connection lost"));
      if (failure === "revoked")
        return Promise.resolve(problem(404, "urn:stube:problem:not-found"));
      if (failure === "stale")
        return Promise.resolve(
          problem(412, "urn:stube:problem:precondition-failed"),
        );
    }
    return Promise.resolve(
      Response.json({
        content_etag: JSON.stringify(String(version + 1)),
        previous: { version, size: 2048, replaced_at: "2026-12-01T10:00:00Z" },
      }),
    );
  };
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(el, ctx);
  cleanup = () => handle.unmount();
  fireEvent.click(await screen.findByText("Budget.txt"));
  fireEvent.click(screen.getByRole("button", { name: "Details" }));
  await screen.findByText("Previous save");
  return { writes, path };
}

async function click(name: string) {
  fireEvent.click(await screen.findByRole("button", { name }));
}

it("owner_can_cancel_restore_and_undo", async () => {
  const { writes, path } = await details();
  await click("Restore previous save");
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("Anyone with access");
  expect(await axeViolations(dialog)).toEqual([]);
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(writes).toEqual([]);
  await click("Restore previous save");
  await click("Restore");
  await click("Undo restore");
  await click("Restore");
  await waitFor(() => {
    expect(writes).toHaveLength(2);
  });
  expect(writes[0]).toEqual([`${path}/1/restore`, '"2"', expect.any(String)]);
  expect(writes[1]).toEqual([`${path}/2/restore`, '"3"', expect.any(String)]);
  expect(writes[0]?.[2]).not.toBe(writes[1]?.[2]);
});

it("stale_restore_prompts_refresh", async () => {
  const { writes } = await details("stale");
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText(/file changed/i);
  await click("Refresh history");
  await click("Restore previous save");
  await click("Restore");
  expect(writes[1]?.[1]).toBe('"3"');
});

it("retries an uncertain restore with the same key and save", async () => {
  const { writes } = await details("lost");
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText(/could not confirm/i);
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText("Previous save restored.");
  expect(writes[1]).toEqual(writes[0]);
});

it("removes the previous save when access is revoked", async () => {
  await details("revoked");
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText("History is no longer available.");
  expect(screen.queryByText("Restore previous save")).toBeNull();
  expect(screen.queryByText(/^Replaced /)).toBeNull();
});

it("checks for a first overwrite without reopening Details", async () => {
  await details("empty");
  await screen.findByText("No previous save yet.");
  await click("Refresh history");
  await screen.findByRole("button", { name: "Restore previous save" });
});
