// The share page's side of its media worker (design D27), against a stand-in for the browser.
import { afterEach, describe, expect, it, vi } from "vitest";

const WORKER = "https://stube.example/s/media-worker.js";
const CONTENT =
  "/api/files/v1/files/0190aa00-0000-7000-8000-000000000001/content?disposition=inline";

/** A browser whose worker already controls the page, unless `controlled` is false. */
function browser({ controlled = true, found = false } = {}) {
  const page = new EventTarget();
  const unregister = vi.fn(() => Promise.resolve(true));
  const registration = {
    active: null,
    scope: "https://stube.example/s/",
    unregister,
  };
  const register = vi.fn(() => Promise.resolve(registration));
  const container = Object.assign(new EventTarget(), {
    controller: controlled ? { scriptURL: WORKER } : null,
    startMessages: () => undefined,
    getRegistration: () => Promise.resolve(found ? registration : undefined),
    register,
  });
  vi.stubGlobal("navigator", {
    userAgent: "Chrome",
    serviceWorker: container,
  });
  vi.stubGlobal("location", { origin: "https://stube.example" });
  vi.stubGlobal("addEventListener", page.addEventListener.bind(page));
  const leavePage = (persisted: boolean) =>
    page.dispatchEvent(Object.assign(new Event("pagehide"), { persisted }));
  return { container, register, unregister, leavePage };
}

/** A link that renews as asked. */
const link = () => ({
  token: () => Promise.resolve("tok"),
  refused: () => Promise.resolve(),
});

const nonceOf = (address: string | undefined) => address?.split("/").at(-2);

/** The tokens the page answers the worker's question for `nonce` with. */
async function asked(container: EventTarget, nonce: string | undefined) {
  const told: unknown[] = [];
  container.dispatchEvent(
    Object.assign(new Event("message"), {
      data: { type: "stube-media", nonce },
      ports: [{ postMessage: (data: unknown) => told.push(data) }],
    }),
  );
  await new Promise((done) => setTimeout(done, 0));
  return told;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

describe("media", () => {
  it("answers_the_worker_at_once_when_there_is_no_token", async () => {
    const { container } = browser();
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
    media?.release();
    expect(media?.streamUrl(CONTENT)).toBeUndefined();
  });

  it("keeps_one_registration_for_the_page_across_links", async () => {
    const { container, register, unregister, leavePage } = browser();
    const { startMedia } = await import("../../src/share/media.ts");
    const first = startMedia(link(), () => undefined);
    await first?.ready;
    const old = nonceOf(first?.streamUrl(CONTENT));
    first?.release();
    const second = startMedia(link(), () => undefined);
    await second?.ready;
    const now = nonceOf(second?.streamUrl(CONTENT));

    expect(register).toHaveBeenCalledOnce();
    expect(unregister).not.toHaveBeenCalled();
    // Each link has its own address, and only the one that is open is answered.
    expect(now).not.toBe(old);
    expect(first?.streamUrl(CONTENT)).toBeUndefined();
    expect(await asked(container, old)).toEqual([]);
    expect(await asked(container, now)).toEqual([{ token: "tok" }]);

    // A page kept for Back keeps it; one that goes removes it.
    leavePage(true);
    expect(unregister).not.toHaveBeenCalled();
    leavePage(false);
    expect(unregister).toHaveBeenCalledOnce();
  });

  it("never_unregisters_the_worker_that_controls_a_staying_page", async () => {
    const { unregister, leavePage } = browser({ found: true });
    const { clearLeftover } = await import("../../src/share/media.ts");
    await clearLeftover();
    expect(unregister).not.toHaveBeenCalled();
    leavePage(false);
    expect(unregister).toHaveBeenCalledOnce();
  });

  it("removes_a_leftover_that_does_not_control_the_page_at_once", async () => {
    const { unregister } = browser({ found: true, controlled: false });
    const { clearLeftover } = await import("../../src/share/media.ts");
    await clearLeftover();
    expect(unregister).toHaveBeenCalledOnce();
  });
});
