import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { SharePanel } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

beforeAll(async () => {
  await import("../src/SharePanelBody.svelte");
}, 60_000);
afterEach(cleanup);

const OBJECT = "stube:photos:asset:0190aa00-0000-7000-8000-000000000051";
const object = encodeURIComponent(OBJECT);

function panel(items: unknown[] = []) {
  const create = vi.fn<(body: unknown) => unknown>(() => ({
    id: "stube:core:link:0190aa00-0000-7000-8000-000000000071",
    url: "https://stube.example/s/#secret",
  }));
  const ctx = createTestContext({
    api: {
      "POST /api/v1/authz/check": { allowed: true },
      [`GET /api/v1/share-links?object=${object}&limit=200`]: {
        items,
        next_cursor: null,
      },
      "POST /api/v1/share-links": async (request: Request) =>
        Response.json(create(await request.json()), { status: 201 }),
    },
  });
  render(SharePanel, {
    ctx,
    object: OBJECT,
    formats: { date: (iso: string) => iso },
    people: false,
    password: true,
  });
  return { create, asked: ctx.calls.api, me: ctx.session.accountId };
}

const password = () => screen.findByLabelText("Password (optional)");
const make = () => screen.getByRole("button", { name: "Create link" });

const linkOf = (maker: string | null, has_password = false) => ({
  id: "stube:core:link:0190aa00-0000-7000-8000-000000000072",
  role: "viewer",
  created_by: maker,
  created_at: "2026-12-01T10:00:00Z",
  expires_at: "2026-12-08T10:00:00Z",
  has_password,
  object: { id: OBJECT, type: "photos/asset", title: "IMG", icon: "asset" },
});
const button = (name: string) => screen.queryByRole("button", { name });
const primary = (name: string) =>
  screen.getByRole("button", { name }).classList.contains("primary");

describe("SharePanel for links alone", () => {
  it("offers_no_people_and_asks_for_neither_members_nor_shares", async () => {
    const { asked } = panel();
    await password();
    expect(screen.queryByRole("combobox", { name: "Person" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
    expect(asked.filter((call) => /members|\/shares\?/.test(call))).toEqual([]);
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("makes_a_link_of_seven_days_without_a_password", async () => {
    const { create } = panel();
    await password();
    await userEvent.click(make());
    await screen.findByLabelText("Link");
    const body = create.mock.calls[0]?.[0] as Record<string, string>;
    expect(Object.keys(body).sort()).toEqual(["expires_at", "object", "role"]);
    const days =
      (Date.parse(body["expires_at"] ?? "") - Date.now()) / 86_400_000;
    expect(days).toBeGreaterThan(6.9);
    expect(days).toBeLessThanOrEqual(7);
  });

  it("sends_a_chosen_password_once_and_not_a_short_one", async () => {
    const { create } = panel();
    const field = await password();
    await userEvent.type(field, "too short");
    expect(make()).toHaveProperty("disabled", true);
    await userEvent.type(field, " no more");
    await userEvent.click(make());
    await waitFor(() => {
      expect(create).toHaveBeenCalled();
    });
    expect(create.mock.calls[0]?.[0]).toMatchObject({
      password: "too short no more",
    });
    // The next link starts without the last one's password.
    await userEvent.click(
      await screen.findByRole("button", { name: "New link" }),
    );
    expect(await password()).toHaveProperty("value", "");
  });

  it("makes_create_link_the_one_primary_action_before_a_link", async () => {
    panel();
    await password();
    expect(primary("Create link")).toBe(true);
    expect(button("New link")).toBeNull();
  });

  it("offers_to_copy_a_new_link_and_hides_the_form", async () => {
    panel();
    await password();
    await userEvent.click(make());
    await screen.findByLabelText("Link");
    expect(primary("Copy link")).toBe(true);
    await waitFor(() => {
      expect(document.activeElement).toBe(button("Copy link"));
    });
    expect(button("Create link")).toBeNull();
    expect(screen.queryByLabelText("Password (optional)")).toBeNull();
    expect(
      screen.queryByRole("combobox", { name: "Expires after" }),
    ).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "New link" }));
    await waitFor(async () => {
      expect(document.activeElement).toBe(await password());
    });
    expect(primary("Create link")).toBe(true);
    expect(primary("Copy link")).toBe(false);
  });

  it("shows_an_existing_link_with_end_link_and_the_form_behind_new_link", async () => {
    const { me } = panel();
    cleanup();
    panel([linkOf(me, true)]);
    await screen.findByText(/You already have a link here/);
    expect(screen.getByText(/Expires .* · Password/)).toBeTruthy();
    expect(button("End link")?.textContent.trim()).toBe("End link");
    expect(button("Create link")).toBeNull();
    expect(screen.queryByLabelText("Password (optional)")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "New link" }));
    expect(await password()).toBeTruthy();
    expect(make()).toBeTruthy();
  });

  it.each([false, true])(
    "marks_the_newest_link_while_its_address_is_shown, people: %s",
    async (people) => {
      const made: ReturnType<typeof linkOf>[] = [linkOf(null)];
      const ctx = createTestContext({
        api: {
          "POST /api/v1/authz/check": { allowed: true },
          "GET /api/v1/household/members": { items: [] },
          [`GET /api/v1/shares?object=${object}&limit=200`]: { items: [] },
          [`GET /api/v1/share-links?object=${object}&limit=200`]: () =>
            Response.json({ items: made, next_cursor: null }),
          "POST /api/v1/share-links": () => {
            const id = `stube:core:link:new-${String(made.length)}`;
            made.push({ ...linkOf(null), id });
            return Response.json(
              { id, url: `https://stube.example/s/#${id}` },
              { status: 201 },
            );
          },
        },
      });
      render(SharePanel, {
        ctx,
        object: OBJECT,
        formats: { date: (iso: string) => iso.slice(0, 10) },
        people,
      });
      const marks = () =>
        screen
          .getAllByText(/Expires 2026/)
          .map((line) => line.textContent.trim().startsWith("Just made · "));
      await screen.findByText(/Expires 2026/);
      expect(marks()).toEqual([false]);

      if (!people)
        await userEvent.click(screen.getByRole("button", { name: "New link" }));
      await userEvent.click(make());
      await waitFor(() => {
        expect(marks()).toEqual([false, true]);
      });

      // The next one is the newest then, and the only one marked.
      if (!people)
        await userEvent.click(screen.getByRole("button", { name: "New link" }));
      await userEvent.click(make());
      await waitFor(() => {
        expect(marks()).toEqual([false, false, true]);
      });
    },
  );
});
