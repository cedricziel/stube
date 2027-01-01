import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const UUID = "00000000-0000-7000-8000-000000000001";
const id = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const photo = (n: number) => ({
  id: id(n),
  taken_local: `2026-07-${String(10 + n)} 10:00:00.0`,
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
});
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

const PIXEL =
  "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

interface Patch {
  readonly ifMatch: string | null;
  readonly body: string;
}

/** The owner's album of photos 1..3 whose cover is photo 1, taking `PATCH` as the server does. */
async function openAlbum(width: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(ALBUM)}`,
  });
  // A preview that loads, so that only a test decides when it fails.
  ctx.api.mediaUrl = () => PIXEL;
  const state = { cover: id(1) as string | null, title: "Summer", revision: 1 };
  const patches: Patch[] = [];
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname.endsWith("/assets"))
      return Promise.resolve(
        json({ items: [1, 2, 3].map(photo), next_cursor: null }),
      );
    if (url.pathname.endsWith(UUID)) {
      if (init?.method === "PATCH") {
        const sent = {
          ifMatch: new Headers(init.headers).get("if-match"),
          body: typeof init.body === "string" ? init.body : "",
        };
        patches.push(sent);
        if (sent.ifMatch !== `"${String(state.revision)}"`)
          return Promise.resolve(
            new Response(
              JSON.stringify({
                type: "urn:stube:problem:precondition-failed",
                title: "Precondition failed",
                status: 412,
              }),
              {
                status: 412,
                headers: { "content-type": "application/problem+json" },
              },
            ),
          );
        const wanted = JSON.parse(sent.body) as { cover?: string | null };
        if (wanted.cover !== undefined) state.cover = wanted.cover;
        state.revision += 1;
      }
      return Promise.resolve(
        json({
          id: ALBUM,
          title: state.title,
          description: "",
          cover: state.cover,
          sort: "taken_desc",
          revision: state.revision,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    }
    return Promise.resolve(json({ items: [], next_cursor: null }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return {
    state,
    patches,
    /** Another device edits the album behind the screen's back. */
    elsewhere(change: { cover?: string | null; title?: string }) {
      Object.assign(state, change);
      state.revision += 1;
    },
  };
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const viewer = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const button = (name: string) => {
  const found = [
    ...(viewer()?.querySelectorAll<HTMLButtonElement>("button") ?? []),
  ].find(
    // The narrow and the wide form of an action are both there; only one of them is shown.
    (b) =>
      (b.getAttribute("aria-label") ?? b.textContent.trim()) === name &&
      b.checkVisibility(),
  );
  if (!found) throw new Error(`no ${name} button`);
  return found;
};
const statusRegion = () => {
  const region = viewer()?.querySelector('[role="status"]');
  if (!region) throw new Error("no status region");
  return region;
};

/** Every distinct non-empty text the region says from now on, in order. */
function listen(region: Element) {
  const said: string[] = [];
  const observer = new MutationObserver(() => {
    const text = region.textContent.trim();
    if (text !== "" && said.at(-1) !== text) said.push(text);
  });
  observer.observe(region, {
    subtree: true,
    childList: true,
    characterData: true,
  });
  return {
    said,
    stop: () => {
      observer.disconnect();
    },
  };
}

async function openViewerOnSecond(width: number) {
  const server = await openAlbum(width);
  await waitFor(() => {
    expect(tiles()).toHaveLength(3);
  });
  const second = tiles()[1];
  if (!second) throw new Error("no second photo");
  await userEvent.click(second);
  await waitFor(() => {
    expect(viewer()).not.toBeNull();
  });
  return server;
}

const NAME = "Set as album cover";
/** What keeps the focus after a choice: the button itself, or "More" where it is behind that. */
const coverOpener = (width: number) => button(width < 496 ? "More" : NAME);

/** Goes to the cover in the open menu, the last action before "Remove from album". */
async function toCoverInMenu() {
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("role")).toBe("menuitem");
  });
  await userEvent.keyboard("{End}{ArrowUp}");
  await waitFor(() => {
    expect(document.activeElement).toBe(button(NAME));
  });
}

/** Chooses the cover with the keyboard. */
async function chooseCover(width: number) {
  await waitFor(() => {
    expect(coverOpener(width).getBoundingClientRect().height).toBeGreaterThan(
      0,
    );
  });
  coverOpener(width).focus();
  await userEvent.keyboard("{Enter}");
  if (width >= 496) return;
  await toCoverInMenu();
  await userEvent.keyboard("{Enter}");
}
const CONFLICT = "The album was changed elsewhere. Choose the cover again.";

describe("The album actions of the viewer on a phone", () => {
  it.each([320, 390])(
    "sit_behind_more_at_%i_and_the_buttons_keep_to_one_row",
    async (width) => {
      const server = await openViewerOnSecond(width);

      await waitFor(() => {
        expect(button("More").getBoundingClientRect().height).toBeGreaterThan(
          0,
        );
      });
      const inTheRow = [
        ...(viewer()?.querySelectorAll(
          ".tools button:not([role='menuitem'])",
        ) ?? []),
      ]
        .filter((each) => each.checkVisibility())
        .map((each) => each.textContent.trim());
      expect(inTheRow).not.toContain(NAME);
      expect(inTheRow).not.toContain("Remove from album");
      const rows = new Set(
        [
          ...(viewer()?.querySelectorAll(
            ".viewer-actions button:not([role='menuitem'])",
          ) ?? []),
        ]
          .map((each) => each.getBoundingClientRect())
          .filter((box) => box.height > 0)
          .map((box) => Math.round(box.top)),
      );
      expect(rows.size).toBe(1);

      await userEvent.click(button("More"));
      await userEvent.click(page.getByRole("menuitem", { name: NAME }));
      await waitFor(() => {
        expect(server.state.cover).toBe(id(2));
      });
      expect(document.activeElement).toBe(button("More"));
    },
  );
});

describe("The menu of the viewer on a phone", () => {
  it("keeps_the_focus_when_the_picture_behind_it_fails_so_enter_still_chooses", async () => {
    const server = await openViewerOnSecond(320);
    const preview = viewer()?.querySelector<HTMLImageElement>("img.preview");
    if (!preview) throw new Error("no preview");
    await waitFor(() => {
      expect(button("More").getBoundingClientRect().height).toBeGreaterThan(0);
    });
    button("More").focus();
    await userEvent.keyboard("{Enter}");
    await toCoverInMenu();

    // The viewer loses its zoom with the picture, and looks for a focus that was left without a control.
    preview.dispatchEvent(new Event("error"));
    await tick();
    await tick();

    expect(document.activeElement).toBe(button(NAME));
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(server.state.cover).toBe(id(2));
    });
  });
});

describe.each([
  ["phone 320", 320],
  ["phone 414", 414],
  ["desktop 1280", 1280],
])("Set as album cover in the viewer at %s", (_, width) => {
  it("the_action_is_visible_inside_the_screen_beside_remove_and_operable_from_the_keyboard", async () => {
    const server = await openViewerOnSecond(width);

    // On a phone both actions are in the menu; its layout there has a test of its own above.
    if (width >= 496) {
      const box = button(NAME).getBoundingClientRect();
      const other = button("Remove from album").getBoundingClientRect();
      expect(button(NAME).textContent.trim()).toBe(NAME);
      expect(box.width).toBeGreaterThan(0);
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(window.innerWidth);
      expect(box.top).toBeGreaterThanOrEqual(0);
      expect(box.bottom).toBeLessThanOrEqual(window.innerHeight);
      // Neither button covers the other.
      const apart =
        box.right <= other.left ||
        other.right <= box.left ||
        box.bottom <= other.top ||
        other.bottom <= box.top;
      expect(apart).toBe(true);
    }
    // Nothing in the page or the dialog scrolls sideways.
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      window.innerWidth,
    );
    expect(viewer()?.scrollWidth).toBeLessThanOrEqual(
      viewer()?.clientWidth ?? 0,
    );

    const heard = listen(statusRegion());
    await chooseCover(width);
    await waitFor(() => {
      expect(heard.said).toEqual(["Album cover set."]);
    });
    heard.stop();

    expect(server.patches).toEqual([
      { ifMatch: '"1"', body: JSON.stringify({ cover: id(2) }) },
    ]);
    expect(server.state.cover).toBe(id(2));
    expect(document.activeElement).toBe(coverOpener(width));
    expect(coverOpener(width).getAttribute("aria-busy")).toBeNull();
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      window.innerWidth,
    );
  });

  it("a_stale_choice_is_a_conflict_said_once_nothing_is_resent_and_the_action_stays", async () => {
    const server = await openViewerOnSecond(width);
    server.elsewhere({ cover: id(3) });
    const heard = listen(statusRegion());

    await chooseCover(width);
    await waitFor(() => {
      expect(heard.said).toEqual([CONFLICT]);
    });
    // Give a stray resend the time it would need.
    await new Promise((resolve) => setTimeout(resolve, 200));
    heard.stop();

    expect(server.patches).toHaveLength(1);
    expect(server.state.cover).toBe(id(3));
    expect(heard.said).toEqual([CONFLICT]);
    expect(document.activeElement).toBe(coverOpener(width));
    expect(coverOpener(width).getAttribute("aria-busy")).toBeNull();
    expect(
      coverOpener(width).getBoundingClientRect().right,
    ).toBeLessThanOrEqual(window.innerWidth);

    await chooseCover(width);
    await waitFor(() => {
      expect(server.state.cover).toBe(id(2));
    });
    expect(server.patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"2"']);
  });
});
