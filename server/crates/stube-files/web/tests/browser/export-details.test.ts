import { within } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import { mount } from "../../test/mount.ts";
import { blake3Hex } from "../../src/blake3.ts";
import { pathId } from "../../src/api.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  childrenPath,
  problem,
  node,
} from "../../test/fixtures.ts";
import { axeViolations } from "../../test/axe.ts";
// Loaded here, not while a test waits for it.
import "../../src/FolderExport.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

it("exports a folder from Details", async () => {
  const parent = await navigator.storage.getDirectory();
  const pick = vi.fn().mockResolvedValue(parent);
  vi.stubGlobal("showDirectoryPicker", pick);
  const el = document.createElement("div");
  document.body.append(el);
  const data = new Blob(["trial"]);
  const file = node(fileId(5), ".private.txt", {
    blake3: await blake3Hex(data),
  });
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), [file, node(fileId(6), "Unavailable.txt")]),
      [`GET /api/files/v1/files/${pathId(file.id)}/content`]: () =>
        new Response(data),
      "GET /api/files/v1/spaces/sp_home/changes?since=s1&max_changes=500": {
        created: [],
        updated: [],
        destroyed: [],
        has_more: false,
        new_state: "s1",
      },
    },
  });
  const app = mount(el, ctx);
  try {
    const ui = within(el);
    (await ui.findByRole("button", { name: "More" })).click();
    (await ui.findByRole("menuitem", { name: "Details" })).click();
    const opener = await ui.findByRole("button", { name: "Export folder…" });
    opener.focus();
    opener.click();
    const dialog = within(await ui.findByRole("dialog"));
    expect(dialog.getByText(/including hidden files and folders/)).toBeTruthy();
    expect(pick).not.toHaveBeenCalled();
    dialog.getByRole("button", { name: "Choose destination" }).click();
    // This waits for the export itself, which on a busy machine takes longer than `findBy` waits.
    await dialog.findByText(
      "Unavailable.txt: no checksum",
      {},
      { timeout: 10_000 },
    );
    expect(pick).toHaveBeenCalledWith({ mode: "readwrite" });
    expect(dialog.getByText("1 file verified")).toBeTruthy();
    expect(await axeViolations(ui.getByRole("dialog"))).toEqual([]);
    dialog.getByRole("button", { name: "Close" }).click();
    await vi.waitFor(() => {
      expect(document.activeElement).toBe(opener);
    });
    expect(
      ctx.calls.api.every(
        (call) => call.startsWith("GET ") || !call.includes("/files/"),
      ),
    ).toBe(true);
  } finally {
    await app.unmount();
  }
});

it("can retry a blocked destination and stop an active export", async () => {
  const parent = await navigator.storage.getDirectory();
  const pick = vi
    .fn()
    .mockRejectedValueOnce(new DOMException("Blocked", "NotAllowedError"))
    .mockResolvedValue(parent);
  vi.stubGlobal("showDirectoryPicker", pick);
  const el = document.createElement("div");
  document.body.append(el);
  const file = node(fileId(8), "video.mov", { blake3: "aa".repeat(32) });
  const cancel = vi.fn();
  let revoke = false;
  let changed: () => void = () => {
    throw new Error("Missing change subscription");
  };
  const pending = new Promise<Response>((resolve) => {
    changed = () => {
      revoke = true;
      resolve(
        Response.json({
          created: [],
          updated: [HOME],
          destroyed: [],
          has_more: false,
          new_state: "s2",
        }),
      );
    };
  });
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), [file]),
      [childrenPath(HOME)]: () =>
        revoke
          ? problem(404, "urn:stube:problem:not-found", "Folder unavailable")
          : Response.json({ items: [file], state: "s1", next_cursor: null }),
      "GET /api/files/v1/spaces/sp_home/changes?since=s1&max_changes=500": () =>
        pending,
      [`GET /api/files/v1/files/${pathId(file.id)}/content`]: () =>
        new Response(new ReadableStream({ cancel })),
    },
  });
  const app = mount(el, ctx);
  try {
    const ui = within(el);
    (await ui.findByRole("button", { name: "More" })).click();
    (await ui.findByRole("menuitem", { name: "Details" })).click();
    const opener = await ui.findByRole("button", { name: "Export folder…" });
    opener.focus();
    opener.click();
    const dialog = within(await ui.findByRole("dialog"));
    dialog.getByRole("button", { name: "Choose destination" }).click();
    await dialog.findByRole("alert");
    dialog.getByRole("button", { name: "Choose destination" }).click();
    await dialog.findByText(/Copying and verifying… video.mov/);
    changed();
    await ui.findByText("Folder unavailable");
    dialog.getByRole("button", { name: "Stop" }).click();
    await vi.waitFor(() => {
      expect(cancel).toHaveBeenCalled();
      expect(document.activeElement).toBe(el.querySelector(".files"));
    });
  } finally {
    await app.unmount();
  }
});
