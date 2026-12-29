import "@stube/tokens/tokens.css";
import { mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { IconButton } from "../../src/index.ts";
import OpenerHarness from "./OpenerHarness.svelte";
import TooltipHarness from "./TooltipHarness.svelte";

let close: (() => Promise<void>) | undefined;
afterEach(async () => {
  await close?.();
  close = undefined;
});

/** A window as the shell's loader mounts one: it gets the page's stylesheets once, now. */
function appWindow(): { root: ShadowRoot; target: HTMLElement } {
  const host = document.createElement("div");
  host.style.cssText = "position: fixed; inset: 40px auto auto 200px";
  document.body.append(host);
  const root = host.attachShadow({ mode: "open" });
  const target = document.createElement("div");
  root.append(
    ...[...document.querySelectorAll("style")].map((s) => s.cloneNode(true)),
    target,
  );
  close = async () => {
    await Promise.resolve();
    host.remove();
  };
  return { root, target };
}

const find = (root: ParentNode, selector: string): HTMLElement => {
  const found = root.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
};
const tip = (root: ParentNode): string | undefined =>
  root.querySelector(".tooltip:popover-open")?.textContent.trim();
/** Longer than the pointer has to rest before a tooltip shows. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 700));

describe("Tooltip in an app window", () => {
  // First in this file, so that no earlier tooltip has loaded what one needs.
  it("the_first_one_has_its_style_and_sits_beside_its_button", async () => {
    const { root, target } = appWindow();
    const button = mount(IconButton, {
      target,
      props: { label: "Info", icon: "info" },
    });
    const at = find(root, "button");
    await userEvent.hover(at);
    await expect.poll(() => tip(root)).toBe("Info");
    const shown = find(root, ".tooltip");
    const style = getComputedStyle(shown);
    expect(style.borderTopStyle).toBe("none");
    expect(style.backgroundColor).toBe(inkOf(root));
    const box = shown.getBoundingClientRect();
    const beside = at.getBoundingClientRect();
    expect(box.top).toBeGreaterThanOrEqual(beside.bottom);
    expect(box.top - beside.bottom).toBeLessThan(12);
    expect(
      Math.abs(box.left + box.right - beside.left - beside.right),
    ).toBeLessThan(4);
    await unmount(button);
  });
});

/** The colour `--ink` stands for, as the browser writes it. */
function inkOf(root: ShadowRoot): string {
  const probe = document.createElement("i");
  probe.style.backgroundColor = "var(--ink)";
  root.append(probe);
  const { backgroundColor } = getComputedStyle(probe);
  probe.remove();
  return backgroundColor;
}

describe("Tooltip in a dialog", () => {
  const open = async (how: "click" | "Enter") => {
    const { root, target } = appWindow();
    const harness = mount(TooltipHarness, { target });
    const removeHost = close;
    close = async () => {
      await unmount(harness);
      await removeHost?.();
    };
    const opener = find(root, "button");
    if (how === "click") await userEvent.click(opener);
    else {
      await userEvent.tab();
      expect(root.activeElement).toBe(opener);
      await userEvent.keyboard("{Enter}");
    }
    const info = find(root, '[aria-label="Info"]');
    expect(root.activeElement).toBe(info);
    return { root, info };
  };

  it.each(["click", "Enter"] as const)(
    "opening_it_with_%s_shows_none",
    async (how) => {
      const { root, info } = await open(how);
      await settle();
      expect(tip(root)).toBeUndefined();
      // The focus and its ring stay as the browser decides.
      expect(root.activeElement).toBe(info);
      if (how === "Enter") expect(info.matches(":focus-visible")).toBe(true);
    },
  );

  it("tab_and_the_pointer_still_show_one", async () => {
    const { root, info } = await open("Enter");
    await userEvent.tab();
    await expect.poll(() => tip(root)).toBe("Next photo");
    await userEvent.tab({ shift: true });
    await expect.poll(() => tip(root)).toBe("Info");
    await userEvent.keyboard("{Tab}");
    await expect.poll(() => tip(root)).toBe("Next photo");
    await userEvent.hover(info);
    await expect.poll(() => tip(root)).toBe("Info");
  });
});

describe("Focus that comes back to an opener in an app window", () => {
  const start = async (name: string) => {
    const { root, target } = appWindow();
    const harness = mount(OpenerHarness, { target });
    const removeHost = close;
    close = async () => {
      await unmount(harness);
      await removeHost?.();
    };
    const opener = find(root, `[aria-label="${name}"]`);
    opener.focus();
    await userEvent.keyboard("{Enter}");
    return { root, opener };
  };

  it.each(["Escape", "Close button"])(
    "a_dialog_closed_with_%s_shows_no_tooltip",
    async (how) => {
      const { root, opener } = await start("Open dialog");
      const first = find(root, '[aria-label="Close dialog"]');
      expect(root.activeElement).toBe(first);

      await userEvent.keyboard(how === "Escape" ? "{Escape}" : "{Enter}");

      await expect.poll(() => root.activeElement).toBe(opener);
      await settle();
      expect(tip(root)).toBeUndefined();
      await userEvent.tab();
      await expect.poll(() => tip(root)).toBe("Open popover");
    },
  );

  it("a_dialog_taken_out_of_the_page_gives_the_focus_back", async () => {
    const { root, opener } = await start("Open dialog");

    find(root, "[data-remove]").focus();
    await userEvent.keyboard("{Enter}");

    await expect.poll(() => root.querySelector("dialog")).toBeNull();
    await settle();
    expect(root.activeElement).toBe(opener);
    expect(tip(root)).toBeUndefined();
  });

  it("a_popover_that_opens_shows_no_tooltip", async () => {
    const { root } = await start("Open popover");

    await expect
      .poll(() => root.activeElement)
      .toBe(find(root, '[aria-label="Refresh"]'));
    await settle();
    expect(tip(root)).toBeUndefined();
  });

  it("a_popover_closed_with_Escape_shows_no_tooltip", async () => {
    const { root, opener } = await start("Open popover");
    await expect
      .poll(() => root.activeElement)
      .toBe(find(root, '[aria-label="Refresh"]'));

    await userEvent.keyboard("{Escape}");

    await expect.poll(() => root.activeElement).toBe(opener);
    await settle();
    expect(tip(root)).toBeUndefined();
  });
});
