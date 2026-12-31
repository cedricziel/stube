import { afterEach, describe, expect, it, vi } from "vitest";
import { catalogue, loadUiTexts, translateWindow } from "@stube/ui";

afterEach(() => {
  vi.useRealTimers();
});

/** A window's own catalogue, whose German arrives when the test says so. */
function words() {
  let arrive = (): void => undefined;
  let fail = (): void => undefined;
  const german = new Promise<string>((resolve, reject) => {
    arrive = () => {
      resolve("Hallo");
    };
    fail = () => {
      reject(new Error("chunk"));
    };
  });
  const made = catalogue(
    "Hello",
    () => german,
    () => german,
  );
  return { ...made, arrive, fail };
}

describe("a translated window whose German does not come", () => {
  it("opens_in_english_after_ten_seconds_and_stays_english", async () => {
    vi.useFakeTimers();
    const own = words();
    const element = document.createElement("div");
    const opened = vi.fn();
    void translateWindow(element, "de", own.load)?.then(opened);

    await vi.advanceTimersByTimeAsync(9_000);
    expect(opened).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(opened).toHaveBeenCalledWith(await loadUiTexts("en"));

    // What arrives now would change texts that are already on the screen.
    own.arrive();
    await vi.advanceTimersByTimeAsync(0);
    expect(own.texts()).toBe("Hello");
    expect(element.lang).toBe("");
  });

  it("opens_in_english_when_the_german_fails", async () => {
    const own = words();
    const opening = translateWindow(
      document.createElement("div"),
      "de",
      own.load,
    );
    own.fail();

    await expect(opening).resolves.toBe(await loadUiTexts("en"));
    expect(own.texts()).toBe("Hello");
  });

  it("is_german_when_two_windows_wait_for_the_same_catalogue", async () => {
    const own = words();
    const first = translateWindow(
      document.createElement("div"),
      "de",
      own.load,
    );
    const second = translateWindow(
      document.createElement("div"),
      "de",
      own.load,
    );
    own.arrive();
    await first;

    expect(own.texts()).toBe("Hallo");
    await second;
  });
});
