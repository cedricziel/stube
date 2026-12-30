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
    await screen.findByLabelText("New link");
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
    await waitFor(() => {
      expect(field).toHaveProperty("value", "");
    });
  });

  it("tells_the_maker_of_a_link_that_they_have_one", async () => {
    const { me } = panel();
    cleanup();
    panel([
      {
        id: "stube:core:link:0190aa00-0000-7000-8000-000000000072",
        role: "viewer",
        created_by: me,
        created_at: "2026-12-01T10:00:00Z",
        expires_at: "2026-12-08T10:00:00Z",
        has_password: false,
        object: {
          id: OBJECT,
          type: "photos/asset",
          title: "IMG",
          icon: "asset",
        },
      },
    ]);
    await screen.findByText(/You already have a link here/);
    expect(screen.getByRole("button", { name: "End link" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "New link" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Create link" })).toBeNull();
  });
});
