import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import { pageStatus } from "../status.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number, month = "2026-07") => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `${month}-12T10:00:0${String(n)}`,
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
  const monthOf = (item: { taken_local: string }) => item.taken_local.slice(0, 7);
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets") {
      const keys = [...new Set(items.map(monthOf))].sort().reverse();
      return Promise.resolve(
        json(
          {
            buckets: keys.map((key) => ({
              key,
              count: items.filter((item) => monthOf(item) === key).length,
              etag: `"b${key}"`,
            })),
          },
          '"l"',
        ),
      );
    }
    const month = /\/buckets\/(\d{4}-\d{2})$/.exec(url.pathname)?.[1];
    if (month)
      return Promise.resolve(json({ items: items.filter((item) => monthOf(item) === month) }, `"c${month}"`));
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

  it("keyboard_range_across_months", async () => {
    start([tile(1), tile(2), tile(3, "2026-06"), tile(4, "2026-06")]);
    await waitFor(() => {
      expect(options()).toHaveLength(4);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("1 selected");
    });

    await userEvent.keyboard("{Shift>}{ArrowRight}{ArrowRight}{ArrowRight}{/Shift}");

    await waitFor(() => {
      expect(pageStatus().textContent).toBe("4 selected");
    });
    expect(selected()).toHaveLength(4);
    expect(screen.queryByRole("dialog")).toBeNull();
    // Both months are whole, so both checkboxes say so.
    await waitFor(() => {
      expect(screen.getByRole<HTMLInputElement>("checkbox", { name: "Select July 2026" }).checked).toBe(true);
      expect(screen.getByRole<HTMLInputElement>("checkbox", { name: "Select June 2026" }).checked).toBe(true);
    });
    expect(document.activeElement).toBe(listbox);
  });
});
