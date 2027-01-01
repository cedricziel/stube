import { expect, it, vi } from "vitest";
import { createAccount } from "../../src/context/account.ts";
import {
  sessionChanged,
  guardDesktop,
  watchSession,
} from "../../src/context/session-change.ts";

it.each(["signOut", "switchTo"] as const)(
  "ends_other_tab after %s only on success",
  async (action) => {
    const frame = document.createElement("iframe");
    document.body.append(frame);
    const peer = frame.contentWindow;
    if (!peer) throw new Error("Missing browser frame");
    const restart = vi.fn();
    const off = watchSession(peer, restart);
    let denied = true;
    const account = createAccount({
      api: {
        mediaUrl: (path) => path,
        fetch: () =>
          Promise.resolve(
            denied
              ? Response.json({ title: "Denied" }, { status: 403 })
              : new Response(),
          ),
      },
      unsaved: () => Promise.resolve({ here: 0, elsewhere: 0 }),
      forget: () => Promise.resolve(true),
      mayLeave: () => Promise.resolve(true),
      windowStorage: sessionStorage,
      reload: vi.fn(),
      assign: vi.fn(),
    });
    try {
      const before = localStorage.getItem("stube.session-change");
      await expect(account[action]("other")).rejects.toThrow();
      expect(localStorage.getItem("stube.session-change")).toBe(before);
      expect(restart).not.toHaveBeenCalled();
      denied = false;
      await account[action]("other");
      await vi.waitFor(() => {
        expect(restart).toHaveBeenCalledOnce();
      });
    } finally {
      off();
      frame.remove();
    }
  },
);

it("keeps tabs that open together and have no marker yet", async () => {
  const frame = document.createElement("iframe");
  document.body.append(frame);
  const peer = frame.contentWindow;
  if (!peer) throw new Error("Missing browser frame");
  const heardOf = (value: RegExp | null) =>
    new Promise<void>((resolve) => {
      peer.addEventListener("storage", ({ newValue }) => {
        if (value ? value.test(newValue ?? "") : newValue === null) resolve();
      });
    });
  const cleared = heardOf(null);
  localStorage.setItem("stube.session-change", "old");
  localStorage.removeItem("stube.session-change");
  await cleared;
  const restart = vi.fn();
  const off = watchSession(peer, restart);
  const heard = heardOf(/./);
  // This tab looked for a marker before the other one had written its own.
  const early = vi
    .spyOn(Storage.prototype, "getItem")
    .mockReturnValueOnce(null);
  const stop = watchSession(window, vi.fn());
  try {
    await heard;
    expect(restart).not.toHaveBeenCalled();
    peer.dispatchEvent(
      new PageTransitionEvent("pageshow", { persisted: true }),
    );
    expect(restart).not.toHaveBeenCalled();
    sessionChanged();
    await vi.waitFor(() => {
      expect(restart).toHaveBeenCalledOnce();
    });
  } finally {
    early.mockRestore();
    stop();
    off();
    frame.remove();
  }
});

it("rechecks a restored desktop after a missed storage event", () => {
  localStorage.removeItem("stube.session-change");
  const restart = vi.fn();
  const off = watchSession(window, restart);
  try {
    const restore = () =>
      window.dispatchEvent(
        new PageTransitionEvent("pageshow", { persisted: true }),
      );
    restore();
    expect(restart).not.toHaveBeenCalled();
    sessionChanged();
    restore();
    expect(restart).toHaveBeenCalledOnce();
  } finally {
    off();
  }
});

it("hides the old desktop when storage writes fail and navigation stalls", async () => {
  const frame = document.createElement("iframe");
  document.body.append(frame);
  const peer = frame.contentWindow;
  if (!peer) throw new Error("Missing browser frame");
  const restart = vi.fn();
  const signal = guardDesktop(peer, restart);
  const blocked = vi
    .spyOn(Storage.prototype, "setItem")
    .mockImplementation(() => {
      throw new DOMException("Full");
    });
  try {
    sessionChanged();
    await vi.waitFor(() => {
      expect(restart).toHaveBeenCalledOnce();
    });
    expect(signal.aborted).toBe(true);
    expect(peer.document.documentElement.hidden).toBe(true);
  } finally {
    blocked.mockRestore();
    frame.remove();
  }
});

it("restarts a cached page after a failed marker write and missed broadcast", () => {
  localStorage.removeItem("stube.session-change");
  const restart = vi.fn();
  const off = watchSession(window, restart);
  const blocked = vi
    .spyOn(Storage.prototype, "setItem")
    .mockImplementation(() => {
      throw new DOMException("Full");
    });
  try {
    sessionChanged();
    blocked.mockRestore();
    // A new desktop may already have established a fresh baseline.
    const stop = watchSession(window, vi.fn());
    stop();
    window.dispatchEvent(
      new PageTransitionEvent("pageshow", { persisted: true }),
    );
    expect(restart).toHaveBeenCalledOnce();
  } finally {
    blocked.mockRestore();
    off();
  }
});
