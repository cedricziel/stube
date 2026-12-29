import { screen, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { settingsSections } from "../../src/settings/sections.ts";
import { json, openSettings } from "./fixtures.ts";

const home = {
  id: "stube:core:household:00000000-0000-7000-8000-000000000002",
  name: "Lovelace",
  role: "member",
  current: true,
};

const after = (first: Element, second: Element) =>
  Boolean(
    first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING,
  );

describe("Settings: sections", () => {
  it.each(settingsSections().map((s) => [s.label, s.path]))(
    "%s has one title and one sentence",
    (label, route) => {
      const { el } = openSettings({ route });
      const content = el.querySelector<HTMLElement>(".content");
      if (!content) throw new Error("no section");
      const titles = within(content).getAllByRole("heading", { level: 2 });
      expect(titles.map((t) => t.textContent)).toEqual([label]);
      const sentence = content.querySelector("h2 + .intro");
      expect(sentence?.textContent.match(/\./g)).toHaveLength(1);
    },
  );

  it("leaving_a_household_comes_last", async () => {
    openSettings({
      route: "/households",
      api: {
        "GET /api/v1/me/households": json({
          items: [home],
          next_cursor: null,
        }),
      },
    });
    const leave = await screen.findByRole("button", {
      name: "Leave Lovelace",
    });
    const list = screen.getByRole("list", { name: "Your households" });
    expect(list.contains(leave)).toBe(false);
    expect(
      after(screen.getByRole("button", { name: "Members of Lovelace" }), leave),
    ).toBe(true);
  });

  it("signing_out_everywhere_comes_last", async () => {
    openSettings({
      route: "/sessions",
      api: {
        "GET /api/v1/me/sessions": {
          items: [
            {
              id: "s1",
              client: "Stube web",
              household: "Home",
              created_at: "2026-12-01T08:00:00Z",
              last_used_at: null,
              ip: null,
              current: true,
            },
          ],
          next_cursor: null,
        },
      },
    });
    const everywhere = await screen.findByRole("button", {
      name: "Sign out everywhere",
    });
    expect(after(screen.getByText("Stube web"), everywhere)).toBe(true);
  });
});
