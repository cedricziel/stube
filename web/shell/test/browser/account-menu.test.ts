import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { Account } from "../../src/context/account.ts";
import { Toasts } from "../../src/context/toasts.ts";
import AccountMenu from "../../src/dock/AccountMenu.svelte";

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
});

function showMenu(account: Partial<Account>, onsettings?: () => void) {
  const toasts = new Toasts();
  views.push(
    mount(AccountMenu, {
      target: document.body,
      props: {
        account: {
          households: () => Promise.reject(new Error("offline")),
          switchTo: () => Promise.resolve(),
          signOut: () => Promise.resolve(),
          unsaved: () => Promise.resolve({ here: 0, elsewhere: 0 }),
          restart: () => Promise.resolve(true),
          ...account,
        },
        name: "Ada",
        household: { id: "a", name: "Ziel" },
        toasts,
        onsettings,
      },
    }),
  );
  flushSync();
  return toasts;
}

function nth(selector: string, n = 0): Element {
  const el = document.querySelectorAll(selector)[n];
  if (!el) throw new Error(`no ${selector} #${String(n)}`);
  return el;
}
const MENU_BUTTON = "button[aria-label='Account: Ada']";

const entries = () =>
  [...document.querySelectorAll("[role=menuitem]")].map((e) => [
    e.textContent.trim(),
    (e as HTMLButtonElement).disabled,
  ]);

describe("account menu", () => {
  it("falls_back_to_the_bound_household_without_settings", async () => {
    showMenu({});
    await userEvent.click(nth(MENU_BUTTON));
    expect(entries()).toEqual([
      ["Ziel (current)", true],
      ["Sign out", false],
    ]);
  });

  it("warns_before_restart and lets a member cancel sign-out", async () => {
    const signOut = vi.fn(() => Promise.resolve());
    showMenu({ signOut });
    for (const action of ["Cancel", "Sign out"]) {
      await userEvent.click(nth(MENU_BUTTON));
      await userEvent.click(nth("[role=menuitem]", 1));
      expect(signOut).not.toHaveBeenCalled();
      expect(nth("dialog").textContent).toContain("unsaved work");
      await userEvent.click(
        page.getByRole("button", { name: action, exact: true }),
      );
    }
    expect(signOut).toHaveBeenCalledOnce();
  });

  it("failed_switch_shows_a_toast", async () => {
    const toasts = showMenu(
      {
        households: () =>
          Promise.resolve([
            { id: "a", name: "Ziel", role: "owner", current: true },
            { id: "b", name: "Garden club", role: "member", current: false },
          ]),
        switchTo: () => Promise.reject(new Error("Not found")),
      },
      vi.fn(),
    );
    await userEvent.click(nth(MENU_BUTTON));
    await vi.waitFor(() => {
      expect(entries().map(([label]) => label)).toEqual([
        "Ziel (current)",
        "Switch to Garden club",
        "Settings",
        "Sign out",
      ]);
    });
    await userEvent.click(nth("[role=menuitem]", 1));
    await userEvent.click(
      page.getByRole("button", { name: "Switch to Garden club", exact: true }),
    );
    await vi.waitFor(() => {
      expect(toasts.list.map((t) => t.message)).toEqual([
        "Could not switch to Garden club: Not found",
      ]);
    });
  });
});
