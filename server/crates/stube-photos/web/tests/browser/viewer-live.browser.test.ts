import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { viewerStatusText, viewerStatus } from "../status.ts";

const assetId = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const items = [1, 2].map((n) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  has_motion: true,
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
}));

const mounted: (() => void)[] = [];
const urls: string[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A solid-colour PNG, as an object URL. */
async function png(): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = 80;
  canvas.height = 60;
  const paint = present(canvas.getContext("2d"));
  paint.fillStyle = "#c33";
  paint.fillRect(0, 0, 80, 60);
  const blob = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob(resolve, "image/png");
  });
  const url = URL.createObjectURL(present(blob));
  urls.push(url);
  return url;
}

/** A half-second WebM recorded from a canvas, so the page plays a real clip without a fixture file. */
async function recordedClip(): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const paint = present(canvas.getContext("2d"));
  const recorder = new MediaRecorder(canvas.captureStream(10), {
    mimeType: "video/webm",
  });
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
  const url = URL.createObjectURL(new Blob(chunks, { type: "video/webm" }));
  urls.push(url);
  return url;
}

/** Mounts the timeline over two Live Photos, serving `motion` for `/motion`, and opens the first. */
async function openLive(motion: string) {
  const preview = await png();
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) =>
    new URL(path, location.origin).pathname.endsWith("/motion")
      ? motion
      : new URL(path, location.origin).pathname.includes("/thumbnail/")
        ? preview
        : `/__missing__${path}`;
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    return Promise.resolve(
      pathname === "/api/photos/v1/timeline/buckets"
        ? json(
            { buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] },
            '"list"',
          )
        : json({ items }, '"c"'),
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
    expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(2);
  });
  listbox.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("1 of 2 loaded");
  const button = () => screen.getByRole("button", { name: "Play Live Photo" });
  return {
    listbox,
    dialog,
    button,
    video: () => dialog.querySelector("video"),
  };
}

describe("Photos Live Photo playback in a real browser", () => {
  it("live_photo_plays_on_button_and_returns_to_still", async () => {
    const { dialog, button, video } = await openLive(await recordedClip());
    expect(video()).toBeNull();
    let started = false;
    const onPlaying = () => {
      started = true;
    };
    document.addEventListener("playing", onPlaying, true);

    await userEvent.click(button());

    const player = await waitFor(() => present(video()));
    expect(player.getAttribute("src")).toMatch(/^blob:/);
    await waitFor(() => {
      expect(started || player.currentTime > 0).toBe(true);
    });
    document.removeEventListener("playing", onPlaying, true);
    await waitFor(
      () => {
        expect(video()).toBeNull();
      },
      { timeout: 5000 },
    );
    expect(dialog.querySelector("img.preview")).not.toBeNull();
    expect(button().getAttribute("aria-pressed")).toBe("false");
    expect(viewerStatusText()).toBe("");
  });

  it("motion_404_falls_back_to_still", async () => {
    const before = location.href;
    const { dialog, button, video } = await openLive("/__missing__/motion");

    await userEvent.click(button());

    await waitFor(() => {
      expect(viewerStatus().textContent).toBe(
        "The Live Photo can't be played here",
      );
    });
    expect(video()).toBeNull();
    expect(dialog.querySelector("img.preview")).not.toBeNull();
    expect(
      screen.queryByRole("button", { name: "Play Live Photo" }),
    ).toBeNull();
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true);
    });
    expect(document.activeElement).not.toBe(document.body);
    expect(location.href).toBe(before);
  });

  it("keyboard_flow_with_live", async () => {
    const { listbox, dialog, button, video } = await openLive(
      await recordedClip(),
    );

    let tabs = 0;
    while (document.activeElement !== button() && tabs < 8) {
      await userEvent.tab();
      tabs++;
    }
    expect(tabs).toBeGreaterThanOrEqual(1);
    expect(document.activeElement).toBe(button());

    await userEvent.keyboard("{Enter}");
    const player = await waitFor(() => present(video()));
    await userEvent.keyboard("{ArrowRight}");

    expect(dialog.textContent).toContain("2 of 2 loaded");
    expect(player.isConnected).toBe(false);
    expect(player.paused).toBe(true);
    expect(player.hasAttribute("src")).toBe(false);
    expect(video()).toBeNull();

    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined)
    throw new Error("expected the element to exist");
  return value;
}
