import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { leaveFor } from "../../src/settings/leave.ts";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem } from "./fixtures.ts";

vi.mock("../../src/settings/leave.ts", () => ({ leaveFor: vi.fn() }));

const HOME = "stube:core:household:00000000-0000-7000-8000-000000000002";
const LINK = "https://home.example/device-setup#a-token";

const password = (id: string, name: string, more = {}) => ({
  id,
  name,
  prefix: "stube_app_Xy",
  household_id: HOME,
  scopes: ["calendar:read", "calendar:write"],
  created_at: "2026-11-02T08:00:00Z",
  last_used_at: null,
  ...more,
});

const module = (id: string, enabled: boolean, ...protocols: string[]) => ({
  id,
  version: "0.1.0",
  enabled,
  protocols,
});

/** Opens the connect page and keeps what it asks the server for. */
function connect(more: Record<string, unknown> = {}, list: object[] = []) {
  const bodies: unknown[] = [];
  const opened = openSettings({
    route: "/app-passwords?connect=calendar",
    api: {
      "GET /.well-known/stube": {
        public_url: "https://home.example",
        modules: [module("calendar", true, "caldav")],
      },
      "GET /api/v1/me/app-passwords": { items: list, next_cursor: null },
      "GET /api/v1/household/modules": {
        items: [
          module("calendar", true, "caldav"),
          module("contacts", true, "carddav"),
          module("music", true, "subsonic"),
          module("old", false, "caldav"),
        ],
      },
      "POST /api/v1/me/device-setups": async (r: Request) => {
        bodies.push(await r.json());
        return json({ url: LINK, expires_at: "2026-12-28T09:10:00Z" }, 201);
      },
      ...more,
    },
  });
  return { ...opened, bodies };
}

const start = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(
    await screen.findByRole("button", { name: "Set up this device" }),
  );
  return within(await screen.findByRole("dialog"));
};

const on = (platform: string, maxTouchPoints: number) => {
  vi.stubGlobal("navigator", { platform, maxTouchPoints, userAgent: "" });
};

beforeEach(() => {
  on("iPhone", 5);
  vi.mocked(leaveFor).mockClear();
});
afterEach(() => {
  vi.unstubAllGlobals();
});

describe("Settings: set up this device", () => {
  it.each([
    ["iPhone", 5, "iPhone"],
    ["MacIntel", 5, "iPad"],
    ["MacIntel", 0, "Mac"],
  ])("suggests_a_name %s %i", async (platform, touches, name) => {
    on(platform, touches);
    const user = userEvent.setup();
    connect();

    const dialog = await start(user);

    expect(
      dialog.getByRole<HTMLInputElement>("textbox", { name: "Device name" })
        .value,
    ).toBe(name);
  });

  it("opens_the_setup_page", async () => {
    const user = userEvent.setup();
    const { bodies, el } = connect();
    const dialog = await start(user);

    const choices = dialog.getAllByRole<HTMLInputElement>("checkbox");
    expect(choices.map((c) => c.checked)).toEqual([true, true]);
    expect(await axeViolations(el)).toEqual([]);
    await user.click(dialog.getByRole("checkbox", { name: "Contacts" }));
    await user.click(dialog.getByRole("button", { name: "Continue" }));

    await vi.waitFor(() => {
      expect(leaveFor).toHaveBeenCalledExactlyOnceWith(LINK);
    });
    expect(bodies).toEqual([{ name: "iPhone", apps: ["calendar"] }]);
  });

  it("asks_before_replacing_a_device", async () => {
    const user = userEvent.setup();
    const { bodies } = connect({}, [
      password("ap-0", "iPhone"),
      password("ap-1", "iPhone", { scopes: ["contacts:read"] }),
      password("ap-2", "Player", { scopes: ["music:read"] }),
      password("ap-3", "iPad", { household_id: `${HOME}9` }),
    ]);
    const dialog = await start(user);
    const field = dialog.getByRole("textbox", { name: "Device name" });
    expect(dialog.getByRole("status").textContent).toContain(
      "iPhone is already connected",
    );

    // Another household's device and one for other apps stay as they are.
    for (const name of ["iPad", "Player", "New phone"]) {
      await user.clear(field);
      await user.type(field, name);
      expect(dialog.queryByRole("status")).toBeNull();
      expect(dialog.getByRole("button", { name: "Continue" })).toBeTruthy();
    }
    await user.clear(field);
    await user.type(field, "iphone ");
    await user.click(
      dialog.getByRole("button", { name: "Replace and continue" }),
    );

    await vi.waitFor(() => {
      expect(bodies).toEqual([
        {
          name: "iphone",
          apps: ["calendar", "contacts"],
          replaces: ["ap-0", "ap-1"],
        },
      ]);
    });
  });

  it("keeps_a_connection_that_opens_an_app_not_chosen", async () => {
    const user = userEvent.setup();
    const { bodies } = connect({}, [
      password("ap-0", "iPhone"),
      password("ap-1", "iPhone", { scopes: ["contacts:read"] }),
    ]);
    const dialog = await start(user);

    await user.click(dialog.getByRole("checkbox", { name: "Calendar" }));

    expect(dialog.getByText(/opens an app that you did not/)).toBeTruthy();
    await user.click(
      dialog.getByRole("button", { name: "Replace and continue" }),
    );
    await vi.waitFor(() => {
      expect(bodies).toEqual([
        { name: "iPhone", apps: ["contacts"], replaces: ["ap-1"] },
      ]);
    });
  });

  it("says_what_to_do_first", async () => {
    connect();

    const dialog = await start(userEvent.setup());

    expect(dialog.getByText(/Use Safari/)).toBeTruthy();
    expect(dialog.getByText(/remove those accounts/)).toBeTruthy();
  });

  it("makes_one_link_until_the_person_comes_back", async () => {
    const user = userEvent.setup();
    const list: object[] = [];
    const { bodies } = connect({
      "GET /api/v1/me/app-passwords": () => json({ items: list }),
    });
    const dialog = await start(user);
    const button = dialog.getByRole("button", { name: "Continue" });
    await user.click(button);
    await vi.waitFor(() => {
      expect(leaveFor).toHaveBeenCalledOnce();
    });

    await user.click(button);
    expect(bodies).toHaveLength(1);

    // The browser kept this page while the setup page made a password.
    list.push(password("ap-0", "iPhone"));
    window.dispatchEvent(
      new PageTransitionEvent("pageshow", { persisted: true }),
    );
    await vi.waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const again = await start(user);
    expect(again.getByText(/iPhone is already connected/)).toBeTruthy();
  });

  it("shows_a_refusal", async () => {
    const user = userEvent.setup();
    connect({
      "POST /api/v1/me/device-setups": problem(
        429,
        "urn:stube:problem:rate-limited",
        "Too many requests",
      ),
    });
    const dialog = await start(user);

    await user.click(dialog.getByRole("button", { name: "Continue" }));

    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Too many requests",
    );
    expect(leaveFor).not.toHaveBeenCalled();
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("https://home.example/dav/calendar/")).toBeTruthy();
  });

  it.each(["http://home.example", "https://localhost:8443"])(
    "no_button_for_an_unusable_address %s",
    async (public_url) => {
      connect({
        "GET /.well-known/stube": {
          public_url,
          modules: [module("calendar", true, "caldav")],
        },
      });

      expect(await screen.findByText(/cannot use this address/)).toBeTruthy();
      expect(
        screen.queryByRole("button", { name: "Set up this device" }),
      ).toBeNull();
    },
  );

  it("says_where_to_open_the_page_on_another_computer", async () => {
    on("Win32", 0);
    connect();

    expect(
      await screen.findByText(/On an iPhone, iPad or Mac, open this page/),
    ).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Set up this device" }),
    ).toBeNull();
  });
});
