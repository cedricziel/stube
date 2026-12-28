// The share page's side of its media worker (design D27), against a stand-in for the browser.
import { afterEach, describe, expect, it, vi } from "vitest";

const WORKER = "https://stube.example/s/media-worker.js";
const CONTENT =
  "/api/files/v1/files/0190aa00-0000-7000-8000-000000000001/content?disposition=inline";

/** A browser whose worker already controls the page. */
function browser() {
  const container = Object.assign(new EventTarget(), {
    controller: { scriptURL: WORKER },
    startMessages: () => undefined,
    getRegistration: () => Promise.resolve(undefined),
    register: () =>
      Promise.resolve({
        active: null,
        unregister: () => Promise.resolve(true),
      }),
  });
  vi.stubGlobal("navigator", {
    userAgent: "Chrome",
    serviceWorker: container,
  });
  vi.stubGlobal("location", { origin: "https://stube.example" });
  return container;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

describe("media", () => {
  it("answers_the_worker_at_once_when_there_is_no_token", async () => {
    const container = browser();
    const { startMedia } = await import("../../src/share/media.ts");
    const refused = vi.fn(() => Promise.resolve());
    const media = startMedia(
      { token: () => Promise.reject(new Error("no renewal")), refused },
      () => undefined,
    );
    await media?.ready;
    const address = media?.streamUrl(CONTENT) ?? "";
    const nonce = address.split("/").at(-2);
    const told: unknown[] = [];
    const port = { postMessage: (data: unknown) => told.push(data) };
    container.dispatchEvent(
      Object.assign(new Event("message"), {
        data: { type: "stube-media", nonce },
        ports: [port],
      }),
    );
    await vi.waitFor(() => {
      expect(told).toEqual([{ token: null }]);
    });
    expect(refused).toHaveBeenCalled();
    media?.leave();
    expect(media?.streamUrl(CONTENT)).toBeUndefined();
  });
});
