import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keepFresh } from "../src/fresh.ts";

const stops: (() => void)[] = [];
const keep = (
  check: (returned: boolean) => Promise<boolean>,
  every = 60_000,
) => {
  stops.push(keepFresh(check, every));
};
const hidden = () =>
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
const back = () => {
  window.dispatchEvent(new Event("focus"));
};
const ok = () =>
  vi.fn<(returned: boolean) => Promise<boolean>>(() => Promise.resolve(true));

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(0);
});
afterEach(() => {
  for (const stop of stops.splice(0)) stop();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("keeping a window fresh", () => {
  it("tells_a_check_whether_the_page_came_back", async () => {
    const check = ok();
    keep(check);

    await vi.advanceTimersByTimeAsync(60_000);
    back();

    expect(check.mock.calls).toEqual([[false], [true]]);
  });

  it("checks_every_period_and_at_once_on_return", async () => {
    const check = ok();
    keep(check);

    await vi.advanceTimersByTimeAsync(59_000);
    expect(check).toHaveBeenCalledTimes(0);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(check).toHaveBeenCalledTimes(1);
    back();
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("never_checks_while_hidden", async () => {
    const check = ok();
    keep(check);
    hidden();

    await vi.advanceTimersByTimeAsync(600_000);
    back();

    expect(check).not.toHaveBeenCalled();
  });

  it("spreads_the_first_check_so_tabs_do_not_ask_together", async () => {
    vi.spyOn(Math, "random").mockReturnValue(1);
    const check = ok();
    keep(check);

    await vi.advanceTimersByTimeAsync(48_000);

    expect(check).toHaveBeenCalledTimes(1);
  });

  it("skips_while_the_last_check_is_still_running", async () => {
    const check = vi.fn(() => new Promise<boolean>(() => undefined));
    keep(check);

    await vi.advanceTimersByTimeAsync(60_000);
    back();
    await vi.advanceTimersByTimeAsync(600_000);

    expect(check).toHaveBeenCalledTimes(1);
  });

  it("reads_once_more_after_a_return_that_came_while_a_check_ran", async () => {
    const releases: ((done: boolean) => void)[] = [];
    const check = vi.fn(
      () => new Promise<boolean>((resolve) => releases.push(resolve)),
    );
    keep(check);

    back();
    back();
    back();
    expect(check).toHaveBeenCalledTimes(1);
    releases[0]?.(true);
    await vi.advanceTimersByTimeAsync(0);

    expect(check).toHaveBeenCalledTimes(2);
    expect(check).toHaveBeenLastCalledWith(true);
  });

  it("runs_the_checks_of_two_windows_one_after_the_other", async () => {
    let release: (done: boolean) => void = () => undefined;
    const first = vi.fn(
      () => new Promise<boolean>((resolve) => (release = resolve)),
    );
    const second = ok();
    keep(first);
    keep(second);

    back();
    expect(second).not.toHaveBeenCalled();
    release(true);
    await vi.advanceTimersByTimeAsync(0);

    expect(second).toHaveBeenCalledTimes(1);
  });

  it("backs_off_after_failures_also_on_return_and_recovers", async () => {
    let fail = true;
    const check = vi.fn(() =>
      fail ? Promise.reject(new Error("429")) : Promise.resolve(true),
    );
    keep(check);

    await vi.advanceTimersByTimeAsync(60_000);
    back();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(check).toHaveBeenCalledTimes(1);
    fail = false;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(check).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(check).toHaveBeenCalledTimes(3);
  });

  it("tries_once_more_soon_when_coming_back_failed_then_backs_off", async () => {
    const check = vi.fn(() => Promise.resolve(false));
    keep(check);

    back();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(check).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(200_000);
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("checks_at_once_when_the_browser_is_online_again_while_backing_off", async () => {
    const check = vi.fn(() => Promise.resolve(false));
    keep(check);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(check).toHaveBeenCalledTimes(1);

    window.dispatchEvent(new Event("online"));

    expect(check).toHaveBeenCalledTimes(2);
  });

  it("stops_with_the_window", async () => {
    const check = ok();
    const stop = keepFresh(check, 60_000);
    stop();

    await vi.advanceTimersByTimeAsync(120_000);
    back();

    expect(check).not.toHaveBeenCalled();
  });
});
