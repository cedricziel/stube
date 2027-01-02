import { afterEach, describe, expect, it, vi } from "vitest";
import { cdp } from "vitest/browser";
import "@stube/tokens/tokens.css";
import "../../src/shell.css";
import { reflectTextSize } from "../../src/context/services.ts";
// Loaded here, not while a test waits for it.
import "../../src/boot/boot.ts";

const root = document.documentElement;
const scale = () => Number(root.style.getPropertyValue("--text-scale"));
const rem = () => parseFloat(getComputedStyle(root).fontSize);

/** The font size somebody chose in the settings of the browser. */
const browserFont = (standard: number) =>
  cdp().send("Page.setFontSizes", { fontSizes: { standard } });

afterEach(async () => {
  await browserFont(16);
  root.style.removeProperty("--text-scale");
  document.body.replaceChildren();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it("a_phone_held_sideways_enlarges_no_text", () => {
  expect(getComputedStyle(root).getPropertyValue("text-size-adjust")).toBe(
    "100%",
  );
});

describe("text_follows_the_font_size_of_the_browser", () => {
  it.each([
    [16, 1],
    [20, 1.25],
    [24, 1.5],
    [32, 2],
    // What the pages cannot fit is held back, and the spacing with it.
    [72, 2],
    [9, 0.85],
  ])("%i px", async (font, expected) => {
    await browserFont(font);
    const stop = reflectTextSize(root);
    expect(scale()).toBeCloseTo(expected);
    expect(rem()).toBeCloseTo(16 * expected);
    stop();
  });

  it("but not twice when Safari makes only the text bigger", () => {
    // Safari then reports every font size enlarged, also those in pixels.
    const real = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((el) => {
      const size = parseFloat(real(el).fontSize);
      return { fontSize: `${String(size * 1.5)}px` } as CSSStyleDeclaration;
    });
    const stop = reflectTextSize(root);
    expect(scale()).toBe(1);
    stop();
  });

  it("while the page is open", async () => {
    const stop = reflectTextSize(root);
    expect(scale()).toBe(1);
    await browserFont(24);
    await vi.waitFor(() => {
      expect(scale()).toBe(1.5);
    });
    stop();
    expect(root.lastElementChild).toBe(document.body);
  });

  it.each([
    ["the shell", () => import("../../src/main.ts")],
    ["the share page", () => import("../../src/share/main.ts")],
  ])("in %s", async (_page, load) => {
    await browserFont(24);
    vi.stubGlobal("fetch", () => Promise.reject(new TypeError("offline")));
    vi.spyOn(console, "error").mockReturnValue();
    const app = document.createElement("div");
    app.id = "app";
    document.body.append(app);
    await load();
    expect(scale()).toBe(1.5);
    await vi.waitFor(() => {
      expect(app.textContent).not.toBe("");
    });
  });
});
