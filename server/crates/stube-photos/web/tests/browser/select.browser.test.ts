import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import { pageStatus } from "../status.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

function start(items: ReturnType<typeof tile>[]) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] }, '"l"'),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items }, '"c"'));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
}

const options = () => document.querySelectorAll('[role="option"]');
const selected = () => document.querySelectorAll('[role="option"][aria-selected="true"]');

describe("Photos selection in a real browser", () => {
  it("keyboard_select_mode_toggle_and_escape", async () => {
    start([tile(1), tile(2), tile(3)]);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    const button = screen.getByRole("button", { name: "Select" });
    let tabs = 0;
    while (document.activeElement !== button && tabs < 12) {
      await userEvent.tab();
      tabs++;
    }
    expect(document.activeElement).toBe(button);

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(button.getAttribute("aria-pressed")).toBe("true");
    });
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    expect(listbox.getAttribute("aria-multiselectable")).toBe("true");
    const region = pageStatus();
    expect(region.textContent).toBe("");
    // Leaving with nothing selected still says so, once: the member who pressed Esc hears it.
    listbox.focus();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("0 selected");
    });
    expect(button.getAttribute("aria-pressed")).toBe("false");
    expect(document.activeElement).toBe(listbox);
    button.focus();
    await userEvent.keyboard(" ");
    await waitFor(() => {
      expect(button.getAttribute("aria-pressed")).toBe("true");
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("1 selected");
    });
    await userEvent.keyboard("{ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("2 selected");
    });
    expect(selected()).toHaveLength(2);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(pageStatus()).toBe(region);

    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(button.getAttribute("aria-pressed")).toBe("false");
    });
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("0 selected");
    });
    expect(selected()).toHaveLength(0);
    expect(listbox.getAttribute("aria-multiselectable")).toBeNull();
    expect(document.activeElement).toBe(listbox);
  });
});
