import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { pressAndHold } from "../../../../../../web/packages/ui/test/browser/touch.ts";
import { albumPath } from "../../src/albums.ts";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const album = (
  n: number,
  title: string,
  extra: Record<string, unknown> = {},
) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title,
  description: "",
  count: 2,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
  ...extra,
});
const summer = album(1, "Summer");
const empty = album(2, "Empty", { count: 0 });
const looking = album(3, "Sam's trip", {
  role: "viewer",
  owner: SAM,
  shared: true,
});
const adding = album(4, "Party", {
  role: "contributor",
  owner: SAM,
  shared: true,
});

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", etag: '"x"' },
  });

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** The album list at this width; `gone` answers every read of one album with 404. */
async function open({ gone = false, width = 1280, route = "/albums" } = {}) {
  await page.viewport(width, 800);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  const all = [summer, empty, looking, adding];
  const posts: string[] = [];
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (init?.method === "POST") {
      posts.push(url.pathname);
      return Promise.resolve(json({}, 404));
    }
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(
        json({
          items:
            url.searchParams.get("filter") === "shared"
              ? [looking, adding]
              : [summer, empty],
          next_cursor: null,
        }),
      );
    const one = all.find(
      ({ id }) =>
        url.pathname === `/api/photos/v1/albums/${id.split(":").at(-1) ?? ""}`,
    );
    if (one)
      return Promise.resolve(
        gone
          ? json({}, 404)
          : json({
              ...one,
              sort: "taken_desc",
              revision: 1,
              ...(one.role === "viewer"
                ? {}
                : { audience: { everyone: false, accounts: [] } }),
            }),
      );
    if (url.pathname === "/api/v1/shares")
      return Promise.resolve(
        json({
          items: [
            {
              id: "stube:core:share:1",
              object: { id: looking.id },
              subject: SAM,
            },
          ],
          next_cursor: null,
        }),
      );
    return Promise.resolve(
      json({ items: [], buckets: [], albums: [], next_cursor: null }),
    );
  };
  const toasts: string[] = [];
  ctx.toast = (message) => {
    toasts.push(message);
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, posts, toasts };
}

const found = (selector: string) => {
  return waitFor(() => {
    const element = document.querySelector<HTMLElement>(selector);
    if (!element) throw new Error(`no ${selector}`);
    return element;
  });
};
const tile = (of: { id: string }) => found(`[data-album-id="${of.id}"]`);
const row = (of: { id: string }) => found(`[data-album-row="${of.id}"]`);
const menu = () =>
  document.querySelector<HTMLElement>('[role="menu"]:popover-open');
const items = () => [
  ...(menu()?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []),
];
const offered = () =>
  items().map((each) => each.textContent.replace(/\s+/g, " ").trim());
const rightClick = (element: Element) =>
  userEvent.click(element, { button: "right" });
async function choose(name: string) {
  const item = items().find((each) => each.textContent.trim() === name);
  if (!item) throw new Error(`${name} is not offered`);
  await userEvent.click(item);
}
const showShared = () =>
  userEvent.click(page.getByRole("button", { name: /^Shared with me/ }));
const dialog = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const says = (text: string) =>
  waitFor(() => {
    expect(dialog()?.textContent).toContain(text);
  });

describe("The menu of an album", () => {
  it("offers_its_owner_what_the_album_page_offers", async () => {
    await open();

    await rightClick(await tile(summer));

    expect(menu()?.getAttribute("aria-label")).toBe("Actions for Summer");
    expect(offered()).toEqual([
      "Open Enter",
      "Add photos",
      "Edit album",
      "Share",
      "Download album",
    ]);
  });

  it("offers_no_download_of_an_empty_album", async () => {
    await open();

    await rightClick(await tile(empty));

    expect(offered()).toEqual([
      "Open Enter",
      "Add photos",
      "Edit album",
      "Share",
    ]);
  });

  it("offers_a_person_who_may_only_look_no_change", async () => {
    await open();
    await showShared();

    await rightClick(await tile(looking));

    expect(offered()).toEqual(["Open Enter", "Download album", "Leave album"]);
  });

  it("offers_a_person_who_may_add_to_add", async () => {
    await open();
    await showShared();

    await rightClick(await tile(adding));

    expect(offered()).toEqual([
      "Open Enter",
      "Add photos",
      "Download album",
      "Leave album",
    ]);
  });

  it("edits_the_album_and_leaves_the_focus_on_its_page", async () => {
    const { ctx } = await open();
    await rightClick(await tile(summer));

    await choose("Edit album");

    await says("Edit album");
    expect(ctx.route.path).toBe(albumPath(summer.id));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(dialog()).toBeNull();
      expect(document.activeElement?.hasAttribute("data-album-heading")).toBe(
        true,
      );
    });
  });

  it("does_the_action_once", async () => {
    const { ctx } = await open();
    await rightClick(await tile(summer));
    await choose("Edit album");
    await says("Edit album");
    await userEvent.keyboard("{Escape}");

    ctx.navigate("/albums");
    await userEvent.click(await tile(summer));

    await found("[data-album-heading]");
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(dialog()).toBeNull();
  });

  it("shares_from_the_sidebar_while_another_album_is_open", async () => {
    await open({ route: albumPath(empty.id) });

    await rightClick(await row(summer));
    await choose("Share");

    await says("Share “Summer”");
  });

  it("asks_before_leaving_an_album", async () => {
    await open();
    await showShared();
    await rightClick(await tile(looking));

    await choose("Leave album");

    await waitFor(() => {
      expect(dialog()?.querySelector("h1, h2, h3")?.textContent).toBe(
        "Leave album",
      );
    });
  });

  it("says_so_when_the_album_is_gone_and_asks_nothing", async () => {
    await open({ gone: true });
    await rightClick(await tile(summer));

    await choose("Edit album");

    await waitFor(() => {
      expect(document.body.textContent).toContain("This album isn't available");
    });
    expect(dialog()).toBeNull();
  });

  it("downloads_without_opening_the_album_and_says_when_it_cannot", async () => {
    const { ctx, posts, toasts } = await open();
    const item = await tile(summer);
    await rightClick(item);

    await choose("Download album");

    await waitFor(() => {
      expect(toasts).toEqual(["That is no longer available."]);
    });
    expect(posts).toHaveLength(1);
    expect(ctx.route.path).toBe("/albums");
    expect(document.activeElement).toBe(item);
  });

  it("opens_by_keyboard_and_escape_goes_back_to_the_album", async () => {
    await open();
    const item = await tile(summer);
    item.focus();

    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    await waitFor(() => {
      expect(menu()).not.toBeNull();
    });
    await userEvent.keyboard("{Escape}");

    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(item);
  });

  it("opens_by_press_and_hold_and_not_the_album", async () => {
    const { ctx } = await open({ width: 414 });

    await pressAndHold(await tile(summer));

    expect(menu()).not.toBeNull();
    expect(ctx.route.path).toBe("/albums");
  });
});
