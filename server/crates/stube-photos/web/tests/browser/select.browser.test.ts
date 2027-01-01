import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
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
  return page.viewport(414, 896);
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

function start(
  items: ReturnType<typeof tile>[],
  failing: readonly string[] = [],
) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  const monthOf = (item: { taken_local: string }) =>
    item.taken_local.slice(0, 7);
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
    if (month && failing.includes(month))
      return Promise.resolve(
        new Response("{}", {
          status: 500,
          headers: { "content-type": "application/problem+json" },
        }),
      );
    if (month)
      return Promise.resolve(
        json(
          { items: items.filter((item) => monthOf(item) === month) },
          `"c${month}"`,
        ),
      );
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
}

const options = () => document.querySelectorAll('[role="option"]');
const selected = () =>
  document.querySelectorAll('[role="option"][aria-selected="true"]');
/** The heading's box for a month: for the pointer only, and always the selection's own state. */
const box = (month: string) =>
  document.querySelector<HTMLElement>(`[data-month-key="${month}"] .month-box`);
const boxOf = (month: string): HTMLElement => {
  const found = box(month);
  if (!found) throw new Error(`no box for ${month}`);
  return found;
};
const MONTH_BUTTON = /^Select [A-Z][a-z]+ 20\d\d$/;
const monthButton = () => screen.getByRole("button", { name: MONTH_BUTTON });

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
      expect(
        screen.queryByRole("toolbar", { name: "Selection" }),
      ).not.toBeNull();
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
    expect(document.activeElement).toBe(button);
    await userEvent.keyboard(" ");
    await waitFor(() => {
      expect(
        screen.queryByRole("toolbar", { name: "Selection" }),
      ).not.toBeNull();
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
    expect(document.activeElement).toBe(button);
  });

  it("keyboard_range_across_months", async () => {
    await page.viewport(1280, 800);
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

    await userEvent.keyboard(
      "{Shift>}{ArrowRight}{ArrowRight}{ArrowRight}{/Shift}",
    );

    await waitFor(() => {
      expect(pageStatus().textContent).toBe("4 selected");
    });
    expect(selected()).toHaveLength(4);
    expect(screen.queryByRole("dialog")).toBeNull();
    // Both months are whole, so both boxes say so, and the header's button for the active month.
    await waitFor(() => {
      expect(box("2026-07")?.getAttribute("data-coverage")).toBe("all");
      expect(box("2026-06")?.getAttribute("data-coverage")).toBe("all");
    });
    expect(monthButton().getAttribute("aria-pressed")).toBe("true");
    expect(monthButton().textContent.trim()).toBe("Select June 2026");
    // Nothing inside the grid takes a Tab stop.
    expect(
      listbox.querySelectorAll("button:not([tabindex='-1']), input, a[href]"),
    ).toHaveLength(0);
    expect(document.activeElement).toBe(listbox);
  });

  it("keyboard_month_selection_via_button", async () => {
    await page.viewport(1280, 800);
    start([tile(1), tile(2), tile(3, "2026-06"), tile(4, "2026-06")]);
    await waitFor(() => {
      expect(options()).toHaveLength(4);
    });
    const toggle = screen.getByRole("button", { name: "Select" });
    toggle.focus();
    await userEvent.keyboard(" ");
    await waitFor(() => {
      expect(toggle.getAttribute("aria-pressed")).toBe("true");
    });
    // Past the month jump, which keeps its own keys, into the bar.
    await userEvent.tab({ shift: true });
    await userEvent.tab({ shift: true });
    await userEvent.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(monthButton());
    expect(monthButton().textContent.trim()).toBe("Select July 2026");

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(pageStatus().textContent).toBe("2 selected");
    });
    expect(document.activeElement).toBe(monthButton());
    expect(monthButton().getAttribute("aria-pressed")).toBe("true");
    expect(monthButton().textContent.trim()).toBe("Select July 2026");
    expect(box("2026-07")?.getAttribute("data-coverage")).toBe("all");
    expect(box("2026-06")?.getAttribute("data-coverage")).toBe("none");
    expect(screen.queryByRole("dialog")).toBeNull();

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(pageStatus().textContent).toBe("0 selected");
    });
    expect(monthButton().getAttribute("aria-pressed")).toBe("false");
    expect(box("2026-07")?.getAttribute("data-coverage")).toBe("none");
  });

  it("keyboard_escape_from_month_control_keeps_focus", async () => {
    await page.viewport(1280, 800);
    start([tile(1), tile(2), tile(3, "2026-06")]);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    const toggle = screen.getByRole("button", { name: "Select" });
    toggle.focus();
    await userEvent.keyboard(" ");
    // Past the month jump, which keeps its own keys, into the bar.
    await userEvent.tab({ shift: true });
    await userEvent.tab({ shift: true });
    await userEvent.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(monthButton());
    const active = listbox.getAttribute("aria-activedescendant");

    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(toggle.getAttribute("aria-pressed")).toBe("false");
    });
    expect(screen.queryByRole("button", { name: MONTH_BUTTON })).toBeNull();
    // The control went, and the focus went to Select, not to the page.
    await waitFor(() => {
      expect(document.activeElement).toBe(toggle);
    });
    expect(listbox.getAttribute("aria-activedescendant")).toBe(active);
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("0 selected");
    });
  });

  it("month_control_state_matches_selection_after_failed_read", async () => {
    start(
      [tile(1), tile(2), tile(3, "2026-06"), tile(4, "2026-05")],
      ["2026-05"],
    );
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const heading = boxOf("2026-05");

    await userEvent.click(heading);

    await waitFor(() => {
      expect(pageStatus().textContent).toBe(
        "Some months couldn't be loaded; nothing was selected",
      );
    });
    // The box did not tick itself, and it is the same element: nothing remounted around it.
    expect(box("2026-05")?.getAttribute("data-coverage")).toBe("none");
    expect(box("2026-05")).toBe(heading);
    expect(heading.querySelector("svg, .dash")).toBeNull();
    expect(selected()).toHaveLength(0);

    await userEvent.click(boxOf("2026-05"));
    await waitFor(() => {
      expect(pageStatus().textContent).toBe(
        "Some months couldn't be loaded; nothing was selected",
      );
    });
    expect(box("2026-05")?.getAttribute("data-coverage")).toBe("none");
  });

  it("pointer_month_box_keeps_grid_keyboard", async () => {
    start([tile(1), tile(2), tile(3, "2026-06"), tile(4, "2026-06")]);
    await waitFor(() => {
      expect(options()).toHaveLength(4);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    const before = listbox.getAttribute("aria-activedescendant");

    await userEvent.click(boxOf("2026-06"));

    await waitFor(() => {
      expect(pageStatus().textContent).toBe("2 selected");
    });
    expect(boxOf("2026-06").getAttribute("data-coverage")).toBe("all");
    expect(document.activeElement).toBe(listbox);
    await userEvent.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(listbox);
    expect(listbox.getAttribute("aria-activedescendant")).not.toBe(before);
  });
});
