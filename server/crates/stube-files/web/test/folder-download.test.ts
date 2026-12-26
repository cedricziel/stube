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
  vi.unstubAllGlobals();
});

async function detailsFor(
  response: Response,
  save?: () => Promise<{ saved: boolean }>,
  folderArchives = false,
) {
  const saved: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    saved.push(this.download);
  });
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    ...(save ? { save } : {}),
    route: `/folder/${trip.id}`,
    api: {
      ...SPACES,
      ...folder(trip, [], [node(HOME, "")]),
      [archive]: () => response,
    },
  });
  if (folderArchives) Object.assign(ctx.objects, { folderArchives: true });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const ui = within(el);
  const details = await ui.findByRole("button", { name: "Details" });
  if (details.getAttribute("aria-pressed") !== "true") fireEvent.click(details);
  await ui.findByRole("button", { name: "Copy link" });
  return { ui, saved, ctx };
}

it("leaves_directory_export_to_browsers_with_a_picker", async () => {
  vi.stubGlobal("showDirectoryPicker", vi.fn());
  const { ui } = await detailsFor(new Response("PK"));
  expect(ui.queryByRole("button", { name: "Download ZIP" })).toBeNull();
});

async function download(response: Response) {
  const { ui, saved, ctx } = await detailsFor(response);
  fireEvent.click(await ui.findByRole("button", { name: "Download ZIP" }));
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

it.each(["cancel", "denied"])(
  "host_%s_never_falls_back_to_browser",
  async (outcome) => {
    const { ui, saved, ctx } = await detailsFor(
      new Response("PK"),
      () => outcome === "denied"
        ? Promise.reject(new Error("not-found"))
        : Promise.resolve({ saved: false }),
      true,
    );
    const button = await ui.findByRole("button", { name: "Download ZIP" });
    fireEvent.click(button);
    await waitFor(() => {
      expect(ctx.calls.saves).toEqual([trip.id]);
      expect(button.hasAttribute("disabled")).toBe(false);
    });
    expect(ctx.calls.api).not.toContain(archive);
    expect(saved).toEqual([]);
    expect(ctx.calls.toast).toEqual(
      outcome === "cancel"
        ? []
        : [
            {
              message: "Trip could not be downloaded.",
              opts: { kind: "error" },
            },
          ],
    );
  },
);

it("file_only_host_hides_zip", async () => {
  const { ui } = await detailsFor(new Response("PK"), () =>
    Promise.resolve({ saved: true }),
  );
  expect(ui.queryByRole("button", { name: "Download ZIP" })).toBeNull();
});
