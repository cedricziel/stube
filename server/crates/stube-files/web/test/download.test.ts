import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  SPACES,
  fileId,
  filesContext,
  node,
  nodePath,
} from "./fixtures.ts";
import type { SaveResult } from "@stube/sdk";

const ARCHIVE = node(fileId(42), "archive.7z", {
  media_type: "application/x-7z-compressed",
  size: 2048,
});
const GONE = node(fileId(43), "gone.7z", {
  media_type: "application/x-7z-compressed",
  available: false,
});
const download = (id: string): string =>
  `GET /api/files/v1/files/${pathId(id)}/content`;
const SHELL = {
  "GET /api/v1/household/modules": { items: [] },
  "GET /api/v1/ui/manifest": { modules: [] },
  "GET /api/files/v1/spaces/sp_home/changes?since=s1&max_changes=500": {
    created: [],
    updated: [],
    destroyed: [],
    new_state: "s1",
    has_more: false,
  },
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function open(
  file: typeof ARCHIVE,
  save?: (id: string | { id: string }) => Promise<SaveResult>,
  api: Record<string, unknown> = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${file.id}`,
    api: {
      ...SPACES,
      ...SHELL,
      [nodePath(file.id)]: file,
      ...api,
    },
    ...(save ? { save } : {}),
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const button = (el: Element): Promise<HTMLButtonElement> =>
  waitFor(() => {
    const match = el.querySelector<HTMLButtonElement>("button.download");
    if (!match) throw new Error("no Download button");
    return match;
  });

describe("Download in a host with a save dialog", () => {
  it("download_uses_the_hosts_save_dialog", async () => {
    const save = vi.fn().mockResolvedValue({ saved: true });
    const { el, ctx } = open(ARCHIVE, save, {
      [download(ARCHIVE.id)]: () => {
        throw new Error("the page must not read the bytes");
      },
    });

    fireEvent.click(await button(el));

    await waitFor(() => {
      expect(ctx.calls.toast).toEqual([
        { message: "Saved archive.7z.", opts: { kind: "success" } },
      ]);
    });
    expect(save).toHaveBeenCalledExactlyOnceWith(ARCHIVE.id);
    expect(ctx.calls.saves).toEqual([ARCHIVE.id]);
    expect(ctx.calls.api).not.toContain(download(ARCHIVE.id));
  });

  it("a_cancelled_save_shows_nothing", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { el, ctx } = open(
      ARCHIVE,
      vi.fn().mockResolvedValue({ saved: false }),
    );
    const control = await button(el);

    fireEvent.click(control);

    await waitFor(() => {
      expect(ctx.calls.saves).toEqual([ARCHIVE.id]);
      expect(control.disabled).toBe(false);
    });
    expect(ctx.calls.toast).toEqual([]);
    expect(error).not.toHaveBeenCalled();
  });

  it.each([
    ["a_failed_save_toasts_an_error", new Error("failed")],
    [
      "an_unavailable_save_is_an_error_not_a_success",
      Object.assign(new Error("objects.save is not available"), {
        name: "BridgeUnavailableError",
      }),
    ],
  ])("%s", async (_name, failure) => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { el, ctx } = open(ARCHIVE, vi.fn().mockRejectedValue(failure));

    fireEvent.click(await button(el));

    await waitFor(() => {
      expect(ctx.calls.saves).toEqual([ARCHIVE.id]);
    });

    await waitFor(() => {
      expect(ctx.calls.toast).toEqual([
        {
          message: "archive.7z could not be downloaded.",
          opts: { kind: "error" },
        },
      ]);
    });
  });

  it("a_file_that_is_not_available_is_never_offered_to_the_dialog", async () => {
    const save = vi.fn();
    const { el } = open(GONE, save);

    const control = await button(el);

    expect(control.disabled).toBe(true);
    control.click();
    expect(save).not.toHaveBeenCalled();
  });
});

describe("Download in a host without a save dialog", () => {
  it("download_without_a_host_save_keeps_the_browser_download", async () => {
    const created: Blob[] = [];
    Object.defineProperties(URL, {
      createObjectURL: {
        configurable: true,
        value: (blob: Blob) => {
          created.push(blob);
          return "blob:saved";
        },
      },
      revokeObjectURL: { configurable: true, value: () => undefined },
    });
    cleanup.push(() => {
      Reflect.deleteProperty(URL, "createObjectURL");
      Reflect.deleteProperty(URL, "revokeObjectURL");
    });
    const clicked: { href: string; download: string }[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(
      function (this: HTMLAnchorElement) {
        clicked.push({ href: this.href, download: this.download });
      },
    );
    const { el, ctx } = open(ARCHIVE, undefined, {
      [download(ARCHIVE.id)]: () => new Response("bytes"),
    });

    fireEvent.click(await button(el));

    await waitFor(() => {
      expect(clicked).toEqual([{ href: "blob:saved", download: "archive.7z" }]);
    });
    expect(created).toHaveLength(1);
    expect(ctx.calls.saves).toEqual([]);
    expect(ctx.calls.toast).toEqual([]);
  });
});
