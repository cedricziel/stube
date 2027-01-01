import { fireEvent, screen, within, waitFor } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";

const TRIP = node(folderId(42), "Trip");
const EXPORT = "../src/FolderExport.svelte";
const MOUNTED = { ...TRIP, origin: "external" as const };
const archive = `GET /api/files/v1/folders/${pathId(TRIP.id)}/archive`;
const cleanup: (() => unknown)[] = [];

afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.doUnmock(EXPORT);
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function detailsFor(
  response: Response,
  save?: () => Promise<{ saved: boolean }>,
  folderArchives = false,
  trip = TRIP,
) {
  const saved: string[] = [];
  const opened: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    saved.push(this.download);
    opened.push(new URL(this.href).pathname);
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
  return { ui, saved, opened, ctx };
}

it("browsers_with_a_folder_picker_offer_the_export_first_and_the_zip_below", async () => {
  vi.stubGlobal("showDirectoryPicker", vi.fn());
  const { ui } = await detailsFor(new Response("PK"));
  const exported = ui.getByRole("button", { name: "Export folder…" });
  const zip = ui.getByRole("button", { name: "Download ZIP" });
  expect(
    exported.compareDocumentPosition(zip) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
});

it("keeps_the_focus_while_the_export_loads", async () => {
  vi.stubGlobal("showDirectoryPicker", vi.fn());
  let loaded: () => void = () => undefined;
  const loading = new Promise<void>((resolve) => {
    loaded = resolve;
  });
  vi.doMock(EXPORT, async () => {
    await loading;
    return vi.importActual(EXPORT);
  });
  const { ui } = await detailsFor(new Response("PK"));
  const exported = ui.getByRole("button", { name: "Export folder…" });
  exported.focus();
  fireEvent.click(exported);
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(exported);
  loaded();
  expect(
    within(await screen.findByRole("dialog")).getByText(/Trip/),
  ).toBeTruthy();
});

it("says_when_the_export_cannot_load_and_opens_it_the_next_time", async () => {
  vi.stubGlobal("showDirectoryPicker", vi.fn());
  vi.spyOn(console, "error").mockReturnValue(undefined);
  vi.doMock(EXPORT, () => {
    throw new Error("offline");
  });
  const { ui, ctx } = await detailsFor(new Response("PK"));
  const exported = ui.getByRole("button", { name: "Export folder…" });
  exported.focus();
  fireEvent.click(exported);
  await waitFor(() => {
    expect(ctx.calls.toast).toEqual([
      {
        message:
          "The folder export could not be opened. Check the connection and try again.",
        opts: { kind: "error" },
      },
    ]);
  });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(exported);
  vi.doUnmock(EXPORT);
  fireEvent.click(exported);
  expect(await screen.findByRole("dialog")).toBeTruthy();
});

async function download(response: Response) {
  const { ui, saved, opened, ctx } = await detailsFor(response);
  fireEvent.click(await ui.findByRole("button", { name: "Download ZIP" }));
  return { saved, opened, ctx };
}

it("folder_zip_goes_to_the_browsers_own_download", async () => {
  const cancel = vi.fn();
  const response = new Response(new ReadableStream({ cancel }), {
    headers: { "content-type": "application/zip" },
  });
  const blob = vi.spyOn(response, "blob");
  const { saved, opened, ctx } = await download(response);
  await waitFor(() => {
    expect(saved).toEqual(["Trip.zip"]);
  });
  expect(opened).toEqual([archive.slice("GET ".length)]);
  // The page only asked whether the download would be refused, and read none of it.
  expect(cancel).toHaveBeenCalled();
  expect(blob).not.toHaveBeenCalled();
  expect(ctx.calls.toast).toEqual([]);
});

it.each([
  [401, "unauthenticated", "You are signed out. Sign in again to download it."],
  [404, "not-found", "It was removed, or you no longer have access to it."],
  [403, "forbidden", "It was removed, or you no longer have access to it."],
  [429, "rate-limited", "Too many requests. Try again in a moment."],
  [500, "internal", "Server trouble"],
])(
  "refused_folder_zip_%s_is_said_in_the_page_and_starts_nothing",
  async (status, slug, reason) => {
    const { saved, ctx } = await download(
      problem(status, `urn:stube:problem:${slug}`, "Server trouble"),
    );
    await waitFor(() => {
      expect(ctx.calls.toast).toContainEqual({
        message: `Trip could not be downloaded. ${reason}`,
        opts: { kind: "error" },
      });
    });
    expect(saved).toEqual([]);
  },
);

it.each(["cancel", "denied"])(
  "host_%s_never_falls_back_to_browser",
  async (outcome) => {
    const { ui, saved, ctx } = await detailsFor(
      new Response("PK"),
      () =>
        outcome === "denied"
          ? Promise.reject(new Error("not-found"))
          : Promise.resolve({ saved: false }),
      true,
    );
    const button = await ui.findByRole("button", { name: "Download ZIP" });
    fireEvent.click(button);
    await waitFor(() => {
      expect(ctx.calls.saves).toEqual([TRIP.id]);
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

it("mounted_folder_offers_the_zip_and_no_export", async () => {
  vi.stubGlobal("showDirectoryPicker", vi.fn());
  const { ui, saved, opened } = await detailsFor(
    new Response("PK"),
    undefined,
    false,
    MOUNTED,
  );
  expect(ui.queryByRole("button", { name: "Export folder…" })).toBeNull();
  fireEvent.click(ui.getByRole("button", { name: "Download ZIP" }));
  await waitFor(() => {
    expect(saved).toEqual(["Trip.zip"]);
  });
  expect(opened).toEqual([archive.slice("GET ".length)]);
});

it("mounted_folder_that_is_not_reachable_offers_no_zip", async () => {
  const { ui } = await detailsFor(new Response("PK"), undefined, false, {
    ...MOUNTED,
    available: false,
  });
  expect(ui.getByText("Unavailable")).toBeTruthy();
  expect(ui.queryByRole("button", { name: "Download ZIP" })).toBeNull();
});
