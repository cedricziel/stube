import { SvelteSet } from "svelte/reactivity";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiAccess } from "@stube/sdk";
import PhotoTile from "../src/PhotoTile.svelte";
import { assetLabel, type TimelineAsset } from "../src/timeline.ts";

const asset: TimelineAsset = {
  id: "stube:photos:asset:00000000-0000-7000-8000-000000000007",
  taken_local: "2026-07-12 10:00:00.0",
  w: null,
  h: null,
  kind: "video",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
};
const place = { top: 0, left: 0, width: 25, height: 90 };
const tile = () => screen.getByRole("option");
const refusal = (state: "pending" | "failed") =>
  new Response(
    JSON.stringify({ type: "urn:stube:problem:derivative-unavailable", state }),
    { status: 404 },
  );
const image = () => new Response("x", { status: 200 });

function show(answers: (() => Response)[]) {
  const fetch = vi.fn(() =>
    Promise.resolve(
      ((answers.length > 1 ? answers.shift() : answers[0]) ?? image)(),
    ),
  );
  const failed = new SvelteSet<string>();
  const view = render(PhotoTile, {
    asset,
    api: { fetch, mediaUrl: (path: string) => path } as ApiAccess,
    failed,
    ...place,
  });
  return { fetch, failed, view };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("A preview that is still being made", () => {
  it("waits_calmly_and_shows_it_once_it_is_there", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { fetch } = show([
      () => refusal("pending"),
      () => refusal("pending"),
      image,
    ]);

    await fireEvent.error(screen.getByRole("img"));

    await waitFor(() => {
      expect(tile().getAttribute("aria-label")).toBe(
        `${assetLabel(asset)}, preview not ready yet`,
      );
    });
    expect(tile().textContent).not.toContain("Preview unavailable");
    expect(screen.queryByRole("img")).toBeNull();
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenCalledTimes(2);
    // Longer each time.
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(2000);
    await waitFor(() => {
      expect(screen.getByRole("img")).not.toBeNull();
    });
    expect(tile().getAttribute("aria-label")).toBe(assetLabel(asset));
  });

  it("stops_asking_in_the_end_and_when_the_tile_leaves", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const bounded = show([() => refusal("pending")]);
    await fireEvent.error(screen.getByRole("img"));
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(bounded.fetch).toHaveBeenCalledTimes(9);
    bounded.view.unmount();

    const gone = show([() => refusal("pending")]);
    await fireEvent.error(screen.getByRole("img"));
    await waitFor(() => {
      expect(gone.fetch).toHaveBeenCalledTimes(1);
    });
    gone.view.unmount();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(gone.fetch).toHaveBeenCalledTimes(1);
  });

  it("asks_only_while_the_tile_is_on_screen", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    let see: (seen: boolean) => void = () => undefined;
    const disconnect = vi.fn();
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(tell: (entries: { isIntersecting: boolean }[]) => void) {
          see = (isIntersecting) => {
            tell([{ isIntersecting }]);
          };
        }
        observe = vi.fn();
        disconnect = disconnect;
      },
    );
    const { fetch, view } = show([() => refusal("pending")]);
    await fireEvent.error(screen.getByRole("img"));
    await import("../src/preview-wait.ts");
    await vi.advanceTimersByTimeAsync(60_000);
    expect(fetch).not.toHaveBeenCalled();

    see(true);
    await waitFor(() => {
      expect(tile().getAttribute("aria-label")).toContain(
        "preview not ready yet",
      );
    });
    expect(fetch).toHaveBeenCalledTimes(1);

    // Scrolled away: it keeps its tries for when it comes back.
    see(false);
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(fetch).toHaveBeenCalledTimes(1);
    see(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch).toHaveBeenCalledTimes(2);

    view.unmount();
    expect(disconnect).toHaveBeenCalled();
  });

  it("never_asks_for_a_tile_that_left_before_it_could", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const gone = show([() => refusal("pending")]);

    // Gone while the code that asks is still being loaded.
    void fireEvent.error(screen.getByRole("img"));
    gone.view.unmount();
    await import("../src/preview-wait.ts");
    await vi.advanceTimersByTimeAsync(60_000);

    expect(gone.fetch).not.toHaveBeenCalled();
  });

  it("says_unavailable_when_there_is_none", async () => {
    const { failed } = show([() => refusal("failed")]);

    await fireEvent.error(screen.getByRole("img"));

    await waitFor(() => {
      expect(tile().textContent).toContain("Preview unavailable");
    });
    expect(failed.size).toBe(1);
  });

  it("gives_up_on_a_picture_the_server_has_but_the_browser_cannot_show", async () => {
    show([image]);

    await fireEvent.error(screen.getByRole("img"));
    await waitFor(() => {
      expect(screen.getByRole("img")).not.toBeNull();
    });
    await fireEvent.error(screen.getByRole("img"));

    await waitFor(() => {
      expect(tile().textContent).toContain("Preview unavailable");
    });
  });
});
