import "@stube/tokens/tokens.css";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../packages/ui/test/axe.ts";
import NotificationTray from "../../src/dock/NotificationTray.svelte";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

const album = "stube:photos:album:0190aa00-0000-7000-8000-00000000000a";
const notice = (n: number, read = false) => ({
  id: `stube:core:notification:0190aa00-0000-7000-8000-00000000000${String(n)}`,
  kind: "photos.album-photos",
  category: "photos-albums",
  title: "New photos in an album",
  body: "",
  created_at: "2026-07-04T10:15:00Z",
  ...(read ? { read_at: "2026-07-04T11:00:00Z" } : {}),
  subject: { id: album, type: "photos/album", title: `Summer ${String(n)}` },
  actor: { id: "stube:core:account:1", name: "Grace" },
});

/** A server holding `items`; its count is `unread`, else the unread items. */
function server(items = [notice(1), notice(2, true)], unread?: number) {
  const state = { items, on: true };
  const calls: [string, string, unknown][] = [];
  const count = () => unread ?? state.items.filter((i) => !i.read_at).length;
  const preferences = () => ({
    categories: [
      {
        id: "photos-albums",
        title: "Albums",
        channels: { in_app: state.on },
        source: "default",
      },
    ],
  });
  const answer = (path: string, init: RequestInit = {}) => {
    const method = init.method ?? "GET";
    const body: unknown =
      typeof init.body === "string" ? JSON.parse(init.body) : undefined;
    calls.push([method, path, body]);
    if (path.endsWith("/preferences")) {
      if (method === "PATCH") state.on = false;
      return Promise.resolve(Response.json(preferences()));
    }
    if (method === "POST") {
      const ids = (body as { ids?: string[] }).ids;
      state.items = state.items.map((item) =>
        !ids || ids.includes(item.id)
          ? notice(Number(item.id.at(-1)), true)
          : item,
      );
      return Promise.resolve(
        Response.json({ updated: 1, unread_count: count() }),
      );
    }
    if (method === "DELETE") {
      state.items = state.items.filter((item) => !path.endsWith(item.id));
      return Promise.resolve(new Response(null, { status: 204 }));
    }
    return Promise.resolve(
      Response.json({ items: state.items, unread_count: count() }),
    );
  };
  return { fetch: vi.fn(answer), answer, calls };
}

function show(remote = server(), enabled = true) {
  const open = vi.fn(() => Promise.resolve());
  const view = mount(NotificationTray, {
    target: document.body,
    props: {
      enabled,
      api: { fetch: remote.fetch },
      objects: { open, resolve: vi.fn() },
    },
  });
  cleanup.push(() => unmount(view));
  flushSync();
  return { open, ...remote };
}

const bell = () =>
  document.querySelector<HTMLButtonElement>(
    "button[aria-label^='Notifications']",
  );
function present(): HTMLButtonElement {
  const button = bell();
  if (!button) throw new Error("no bell");
  return button;
}
const counted = (label: string) =>
  vi.waitFor(() => {
    expect(bell()?.getAttribute("aria-label")).toBe(label);
  });
const panel = () => document.querySelector("[role='dialog']")?.textContent;

async function openList(): Promise<void> {
  await vi.waitFor(() => {
    expect(bell()).not.toBeNull();
  });
  await userEvent.click(present());
  await vi.waitFor(() => {
    expect(panel()).toContain("Summer 1");
  });
}

describe("notification tray", () => {
  it("lists_and_counts_unread", async () => {
    show();
    await counted("Notifications, 1 unread");
    await openList();

    expect(panel()).toContain("New photos in an album");
    expect(panel()).toMatch(/Grace · \S/);
    expect(panel()).toContain("Summer 2");
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("opens_the_subject_and_marks_read", async () => {
    const { open, calls } = show();
    await openList();

    await userEvent.click(
      page.getByRole("button", { name: /Summer 1/ }).first(),
    );

    await counted("Notifications");
    expect(open).toHaveBeenCalledWith(album);
    expect(calls).toContainEqual([
      "POST",
      "/api/v1/notifications/read",
      { ids: [notice(1).id] },
    ]);
  });

  it("marks_all_and_dismisses", async () => {
    const { calls } = show();
    await openList();

    await userEvent.click(page.getByRole("button", { name: "Mark all read" }));
    await counted("Notifications");
    await userEvent.click(
      page.getByRole("button", { name: "Dismiss: Summer 1" }),
    );

    await vi.waitFor(() => {
      expect(panel()).not.toContain("Summer 1");
    });
    expect(calls).toContainEqual([
      "DELETE",
      `/api/v1/notifications/${notice(1).id}`,
      undefined,
    ]);
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Dismiss: Summer 2",
    );
  });

  it("refetches_when_the_page_becomes_visible", async () => {
    const { fetch } = show();
    await counted("Notifications, 1 unread");
    const before = fetch.mock.calls.length;

    document.dispatchEvent(new Event("visibilitychange"));

    await vi.waitFor(() => {
      expect(fetch.mock.calls.length).toBeGreaterThan(before);
    });
  });

  it("hidden_without_the_feature", () => {
    const { fetch } = show(server(), false);

    expect(bell()).toBeNull();
    expect(fetch).not.toHaveBeenCalled();
  });

  it("shows_99_plus_from_100", async () => {
    show(server([notice(1)], 100));

    await counted("Notifications, 99+ unread");
    expect(bell()?.parentElement?.textContent).toContain("99+");
  });

  it("switches_a_category_off", async () => {
    const { calls } = show();
    await openList();

    await userEvent.click(page.getByText("What to notify me about"));
    await userEvent.click(page.getByRole("switch", { name: "Albums" }));

    await vi.waitFor(() => {
      expect(calls).toContainEqual([
        "PATCH",
        "/api/v1/notifications/preferences",
        { categories: { "photos-albums": { in_app: false } } },
      ]);
    });
    expect(
      page.getByRole("switch", { name: "Albums" }).element().ariaChecked,
    ).toBe("false");
  });

  /** Answers `status` to every `method`, and everything else as `remote` does. */
  function refusing(method: string) {
    const remote = server();
    remote.fetch.mockImplementation((path, init = {}) =>
      init.method === method
        ? Promise.resolve(new Response(null, { status: 500 }))
        : remote.answer(path, init),
    );
    return remote;
  }

  it("keeps_a_switch_as_it_was_when_saving_fails", async () => {
    show(refusing("PATCH"));
    await openList();
    await userEvent.click(page.getByText("What to notify me about"));

    await userEvent.click(page.getByRole("switch", { name: "Albums" }));

    await vi.waitFor(() => {
      expect(panel()).toContain("Not saved");
    });
    expect(
      page.getByRole("switch", { name: "Albums" }).element().ariaChecked,
    ).toBe("true");
  });

  it("says_when_a_dismissal_fails", async () => {
    show(refusing("DELETE"));
    await openList();

    await userEvent.click(
      page.getByRole("button", { name: "Dismiss: Summer 1" }),
    );

    await vi.waitFor(() => {
      expect(panel()).toContain("That did not work.");
    });
    expect(panel()).not.toContain("Dismissed");
    expect(panel()).not.toContain("could not be loaded");
    expect(panel()).toContain("Summer 1");
  });

  it("says_when_it_cannot_load_and_tries_again", async () => {
    const remote = server();
    remote.fetch.mockImplementationOnce(() =>
      Promise.reject(new TypeError("offline")),
    );
    show(remote);
    await vi.waitFor(() => {
      expect(bell()).not.toBeNull();
    });
    await userEvent.click(present());

    await vi.waitFor(() => {
      expect(panel()).toContain("Summer 1");
    });
  });
});
