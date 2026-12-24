import { fireEvent, within, waitFor } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const trip = node(folderId(42), "Trip");
const archive = `GET /api/files/v1/folders/${pathId(trip.id)}/archive`;
const cleanup: (() => unknown)[] = [];

afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

async function download(response: Response) {
  const saved: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    saved.push(this.download);
  });
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${trip.id}`,
    api: {
      ...SPACES,
      ...folder(trip, [], [node(HOME, "")]),
      [archive]: () => response,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const ui = within(el);
  const details = await ui.findByRole("button", { name: "Details" });
  if (details.getAttribute("aria-pressed") !== "true") fireEvent.click(details);
  fireEvent.click(await ui.findByRole("button", { name: "Download folder" }));
  return { saved, ctx };
}

it("downloads_managed_folder_from_details", async () => {
  const { saved, ctx } = await download(
    new Response("PK", { headers: { "content-type": "application/zip" } }),
  );
  await waitFor(() => {
    expect(saved).toEqual(["Trip.zip"]);
  });
  expect(ctx.calls.api).toContain(archive);
});

it("denied_archive_saves_nothing", async () => {
  const { saved, ctx } = await download(
    Response.json(
      { type: "urn:stube:problem:not-found", title: "Not found" },
      { status: 404 },
    ),
  );
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual({
      message: "Trip could not be downloaded.",
      opts: { kind: "error" },
    });
  });
  expect(saved).toEqual([]);
});
