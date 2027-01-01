import { afterEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { viewerStatusText } from "../status.ts";

const id = "00000000-0000-7000-8000-000000000001";
const tile = {
  id: `stube:photos:asset:${id}`,
  taken_local: "2026-07-12T10:00:01",
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
};

const mounted: (() => void)[] = [];

/** 64 KiB of a known, non-repeating-at-byte-level pattern, so a truncated or re-encoded copy differs. */
const payload = Uint8Array.from(
  { length: 64 * 1024 },
  (_, i) => (i * 31 + (i >> 8)) & 0xff,
);

afterEach(() => {
  vi.restoreAllMocks();
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

describe("Photos Download original in a real browser", () => {
  it("download_original_by_keyboard", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    const requests: string[] = [];
    ctx.api.fetch = (path) => {
      const { pathname } = new URL(path, location.origin);
      requests.push(pathname);
      if (pathname === `/api/photos/v1/assets/${id}/original`)
        return Promise.resolve(
          new Response(payload, {
            headers: {
              "content-type": "image/heic",
              "content-disposition":
                "attachment; filename=\"Cafe.heic\"; filename*=UTF-8''Caf%C3%A9%20%E2%82%AC.heic",
            },
          }),
        );
      return Promise.resolve(
        pathname === "/api/photos/v1/timeline/buckets"
          ? json(
              { buckets: [{ key: "2026-07", count: 1, etag: '"b"' }] },
              '"list"',
            )
          : json({ items: [tile] }, '"c"'),
      );
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await waitFor(() => {
      expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(1);
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    const before = location.href;
    const button = screen.getByRole("button", { name: "Download original" });
    const originals = () =>
      requests.filter((path) => path.endsWith("/original"));

    // The browser's save dialog is out of reach, so this watches what the page hands it.
    const saved: { name: string; href: string }[] = [];
    const blobs = new Map<string, Blob>();
    const createObjectURL = URL.createObjectURL.bind(URL);
    vi.spyOn(URL, "createObjectURL").mockImplementation((object) => {
      const url = createObjectURL(object);
      if (object instanceof Blob) blobs.set(url, object);
      return url;
    });
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      saved.push({ name: this.download, href: this.href });
    });
    expect(originals()).toEqual([]);

    let tabs = 0;
    while (document.activeElement !== button && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(tabs).toBeGreaterThanOrEqual(1);
    expect(document.activeElement).toBe(button);
    expect(originals()).toEqual([]);
    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(saved).toHaveLength(1);
    });
    expect(saved[0]?.name).toBe("Café €.heic");
    const blob = blobs.get(saved[0]?.href ?? "");
    expect(blob).toBeInstanceOf(Blob);
    const bytes = new Uint8Array(
      (await blob?.arrayBuffer()) ?? new ArrayBuffer(0),
    );
    expect(bytes.length).toBe(payload.length);
    expect(bytes.every((byte, i) => byte === payload[i])).toBe(true);
    expect(originals()).toEqual([`/api/photos/v1/assets/${id}/original`]);
    expect(location.href).toBe(before);
    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(button);
    expect(dialog.textContent).toContain("1 of 1 loaded");
  });

  it("close_during_download_saves_nothing", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    let release: (() => void) | undefined;
    let signal: AbortSignal | undefined;
    ctx.api.fetch = (path, init) => {
      const { pathname } = new URL(path, location.origin);
      if (pathname === `/api/photos/v1/assets/${id}/original`) {
        signal = init?.signal ?? undefined;
        return new Promise<Response>((resolve) => {
          release = () => {
            resolve(
              new Response(payload, {
                headers: {
                  "content-disposition": 'attachment; filename="late.heic"',
                },
              }),
            );
          };
        });
      }
      return Promise.resolve(
        pathname === "/api/photos/v1/timeline/buckets"
          ? json(
              { buckets: [{ key: "2026-07", count: 1, etag: '"b"' }] },
              '"list"',
            )
          : json({ items: [tile] }, '"c"'),
      );
    };
    const created = vi.spyOn(URL, "createObjectURL");
    const clicked = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => undefined);
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await waitFor(() => {
      expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(1);
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    await screen.findByRole("dialog");
    const button = screen.getByRole("button", { name: "Download original" });
    while (document.activeElement !== button) await userEvent.tab();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(button.getAttribute("aria-busy")).toBe("true");
    });

    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(signal?.aborted).toBe(true);
    release?.();
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(created).not.toHaveBeenCalled();
    expect(clicked).not.toHaveBeenCalled();
    listbox.focus();
    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog");
    expect(viewerStatusText()).toBe("");
    expect(
      screen
        .getByRole("button", { name: "Download original" })
        .hasAttribute("aria-busy"),
    ).toBe(false);
  });
});
