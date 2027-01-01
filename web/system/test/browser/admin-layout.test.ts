import { screen, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { describe, expect, it } from "vitest";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
import { loadAdminTexts } from "../../src/texts/admin/index.ts";
import { loadTexts } from "../../src/texts/index.ts";
import { members, openAdmin, quotas, usage } from "../admin/fixtures.ts";
import { axeViolations } from "../axe.ts";

describe("Admin navigation in a narrow app window", () => {
  const household = {
    "GET /api/v1/household": { id: "h", name: "Home" },
    "GET /api/v1/me": { instance_admin: true },
  };

  function onPhone(route: string, more = {}) {
    const opened = openAdmin({
      route,
      session: { role: "owner" },
      api: { ...household, ...more },
    });
    opened.el.style.cssText = "width: 390px; height: 700px";
    return opened;
  }

  it("a_phone_lists_the_sections_in_groups", async () => {
    const { el } = onPhone("/");
    const nav = await screen.findByRole("navigation", { name: "Admin" });
    await waitFor(() => {
      expect(el.querySelector(".frame.single")).not.toBeNull();
    });
    const groups = within(nav)
      .getAllByRole("list")
      .map((list) => [
        document
          .getElementById(list.getAttribute("aria-labelledby") ?? "")
          ?.textContent.trim(),
        within(list)
          .getAllByRole("link")
          .map((link) => link.textContent.trim()),
      ]);

    expect(groups).toEqual([
      ["Household", ["Members", "Invitations"]],
      ["Backups and storage", ["Backups", "Storage", "Household data"]],
      ["Setup", ["Apps", "Modules", "Search", "Sign-in"]],
    ]);
    // Every row has its icon.
    for (const link of within(nav).getAllByRole("link"))
      expect(link.querySelector("svg")).not.toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("a_phone_opens_one_section_and_returns_to_the_list", async () => {
    const { ctx } = onPhone("/");
    const apps = await screen.findByRole("link", { name: "Apps" });
    apps.focus();
    await userEvent.keyboard("{Enter}");

    expect(
      await screen.findByRole("heading", { name: "Apps", level: 2 }),
    ).toBeTruthy();
    expect(screen.queryByRole("navigation", { name: "Admin" })).toBeNull();
    await userEvent.click(screen.getByRole("link", { name: "Admin" }));
    await screen.findByRole("navigation", { name: "Admin" });
    expect(ctx.calls.navigate.map((n) => n.path)).toEqual(["/apps", "/"]);
  });

  it.each([
    ["/overview", "Backups"],
    ["/members", "Members"],
    ["/invitations", "Invitations"],
    ["/apps", "Apps"],
    ["/storage", "Storage"],
    ["/search", "Search"],
    ["/sign-in", "Sign-in"],
    ["/data", "Household data"],
  ])("the_address_%s_still_opens_its_section", async (route, name) => {
    onPhone(route);

    expect(await screen.findByRole("heading", { name, level: 2 })).toBeTruthy();
  });

  const lists = {
    "GET /api/v1/household/members": members,
    "GET /api/v1/household/invitations": { items: [] },
    "GET /api/v1/system/backup": {
      backup: null,
      alert: null,
      last_update: null,
    },
    "GET /api/v1/storage/quotas": quotas,
    "GET /api/v1/storage/usage": usage,
    "GET /api/v1/household/modules": {
      items: [
        {
          id: "notes",
          name: "Notes",
          version: "1",
          enabled: false,
          protocols: [],
        },
      ],
    },
    "GET /api/v1/search/settings": { language: "english" },
    "GET /.well-known/stube": {},
    "GET /api/v1/household/join-rules": { items: [], providers: [] },
    "GET /api/v1/household/audit/recoveries": { items: [] },
  };

  it.each([
    ["/members", 2],
    ["/invitations", 2],
    ["/overview", 1],
    ["/storage", 2],
    ["/data", 2],
    ["/apps", 1],
    ["/search", 2],
    ["/sign-in", 4],
  ])(
    "the_section_%s_says_what_it_is_for_and_holds_cards",
    async (route, cards) => {
      const { el } = onPhone(route, lists);

      await waitFor(() => {
        expect(
          el.querySelectorAll(".content .card:not(.card .card, .stat)"),
        ).toHaveLength(cards);
      });
      expect(el.querySelectorAll(".content > .intro")).toHaveLength(1);
      expect(await axeViolations(el)).toEqual([]);
    },
  );

  it.each(["en", "de"])(
    "at_360_px_every_role_sits_under_its_name_in_%s",
    async (locale) => {
      await loadTexts(locale);
      await loadAdminTexts(locale);
      const opened = openAdmin({
        route: "/members",
        session: { role: "owner", locale },
        api: { ...household, "GET /api/v1/household/members": members },
      });
      opened.el.style.cssText = "width: 360px; height: 900px";
      await screen.findByRole("textbox");
      await waitFor(() => {
        expect(opened.el.querySelector(".frame.single")).not.toBeNull();
      });
      const rows = await waitFor(() => {
        const found = opened.el.querySelectorAll(".content li");
        expect(found).toHaveLength(3);
        return [...found];
      });

      const rect = (scope: Element, selector: string) => {
        const found = scope.querySelector(selector);
        if (!found) throw new Error(`no ${selector}`);
        return found.getBoundingClientRect();
      };
      for (const row of rows) {
        const box = row.getBoundingClientRect();
        const text = rect(row, ".text");
        // The name stands out from the lines below it.
        const [name, meta] = [...row.querySelectorAll(".text > span")].map(
          (line) => getComputedStyle(line),
        );
        expect(name?.fontWeight).toBe("600");
        expect(meta?.fontSize).toBe("13px");
        // The initial and the name share the first line.
        expect(rect(row, "[aria-hidden]").right).toBeLessThanOrEqual(text.left);
        const controls = row.querySelector(".controls");
        if (!controls) continue;
        const role = rect(controls, ".role");
        const signOut = rect(controls, ":scope > button:first-of-type");
        const remove = rect(controls, ":scope > button:last-of-type");
        expect(role.top).toBeGreaterThanOrEqual(text.bottom);
        expect(role.left).toBeCloseTo(text.left, 0);
        expect(signOut.top).toBeGreaterThanOrEqual(role.bottom);
        expect(remove.top).toBeCloseTo(signOut.top, 0);
        expect(remove.right).toBeLessThanOrEqual(box.right + 0.5);
      }
      await loadTexts("en");
      await loadAdminTexts("en");
    },
  );

  it("storage_keeps_one_gap_between_its_figures_and_cards", async () => {
    const { el } = onPhone("/storage", lists);
    const found = (selector: string, count: number) => {
      const all = [...el.querySelectorAll(selector)];
      expect(all).toHaveLength(count);
      return all.map((element) => element.getBoundingClientRect());
    };
    await waitFor(() => {
      expect(el.querySelector(".frame.single")).not.toBeNull();
      found(".content .stat", 3);
      found(".content .card:not(.card .card, .stat)", 2);
    });
    const tiles = found(".content .stat", 3);
    const cards = found(".content .card:not(.card .card, .stat)", 2);
    const gap = (above?: DOMRect, below?: DOMRect) =>
      Math.round((below?.top ?? 0) - (above?.bottom ?? 0));

    // Tiles of a row line up, and no card holds them.
    expect(tiles[1]?.top).toBeCloseTo(tiles[0]?.top ?? 0, 0);
    expect(el.querySelector(".content .card .stat")).toBeNull();
    expect(gap(tiles.at(-1), cards[0])).toBe(16);
    expect(gap(cards[0], cards[1])).toBe(16);
  });
});
