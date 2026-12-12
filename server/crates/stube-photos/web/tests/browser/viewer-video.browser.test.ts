import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const assetId = (n: number) => `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const items = [
  { n: 1, kind: "video" },
  { n: 2, kind: "photo" },
].map(({ n, kind }) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind,
  duration_ms: kind === "video" ? 500 : null,
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
}));

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

/** A half-second WebM recorded from a canvas, so the page plays a real video without a fixture file. */
async function recordedVideo(): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const paint = present(canvas.getContext("2d"));
  const recorder = new MediaRecorder(canvas.captureStream(10), { mimeType: "video/webm" });
  const chunks: Blob[] = [];
  recorder.ondataavailable = (event) => chunks.push(event.data);
  const stopped = new Promise<void>((resolve) => {
    recorder.onstop = () => {
      resolve();
    };
  });
  recorder.start();
  for (let step = 0; step < 5; step++) {
    paint.fillStyle = `hsl(${String(step * 60)} 80% 50%)`;
    paint.fillRect(0, 0, 64, 64);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  recorder.stop();
  await stopped;
  return URL.createObjectURL(new Blob(chunks, { type: "video/webm" }));
}

describe("Photos video playback in a real browser", () => {
  it("video_player_is_keyboard_operable_and_stops_on_close", async () => {
    const video = await recordedVideo();
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
    ctx.api.mediaUrl = (path) => (path.endsWith("/original") ? video : `/__missing__${path}`);
    ctx.api.fetch = (path) => {
      const { pathname } = new URL(path, location.origin);
      return Promise.resolve(
        pathname === "/api/photos/v1/timeline/buckets"
          ? json({ buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] }, '"list"')
          : json({ items }, '"c"'),
      );
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const listbox = await screen.findByRole("listbox", { name: "Photo timeline" });
    await waitFor(() => {
      expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(2);
    });

    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    const player = present(dialog.querySelector("video"));
    expect(dialog.textContent).toContain("1 of 2 loaded");
    for (let tabs = 0; tabs < 8 && document.activeElement !== player; tabs++)
      await userEvent.tab();
    expect(document.activeElement).toBe(player);

    await userEvent.keyboard("{ArrowRight}");
    expect(dialog.textContent).toContain("1 of 2 loaded");
    expect(dialog.contains(player)).toBe(true);

    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(player.isConnected).toBe(false);
    expect(player.paused).toBe(true);
    expect(player.hasAttribute("src")).toBe(false);
    expect(document.querySelector("video")).toBeNull();
    expect(document.activeElement).toBe(listbox);
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("expected the element to exist");
  return value;
}
