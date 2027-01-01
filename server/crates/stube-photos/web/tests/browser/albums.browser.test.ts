import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const album = (n: number) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});

const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

/** Opens this route at this width: three photos and two pages of albums behind the Albums tab. */
async function openAt(
  width: number,
  route = "/",
  {
    empty = false,
    gate,
    create,
    finalPage,
  }: {
    empty?: boolean;
    gate?: Promise<void>;
    /** Answers the nth create (from 1) instead of the default 201. */
    create?: (n: number, title: string) => Promise<Response>;
    /** Holds the final page of albums until it settles. */
    finalPage?: Promise<void>;
  } = {},
) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  const requests: string[] = [];
  const posts: { key: string | null; title: string }[] = [];
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    requests.push(url.pathname);
    if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
      const title = (
        JSON.parse(typeof init.body === "string" ? init.body : "{}") as {
          title: string;
        }
      ).title;
      posts.push({
        key: new Headers(init.headers).get("idempotency-key"),
        title,
      });
      if (create) return create(posts.length, title);
    }
    if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST")
      return (gate ?? Promise.resolve()).then(
        () =>
          new Response(
            JSON.stringify({
              ...album(9),
              title: (
                JSON.parse(
                  typeof init.body === "string" ? init.body : "{}",
                ) as { title: string }
              ).title,
              sort: "manual",
              revision: 1,
            }),
            { status: 201, headers: { "content-type": "application/json" } },
          ),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count: 3, etag: '"b"' }] }),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items: [tile(1), tile(2), tile(3)] }));
    // The sidebar's reads are left empty: these tests are about the page's own list.
    if (
      url.pathname === "/api/photos/v1/albums" &&
      url.searchParams.has("limit")
    )
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname === "/api/photos/v1/albums" && empty)
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname === "/api/photos/v1/albums") {
      if (url.searchParams.get("cursor") !== "c2")
        return Promise.resolve(
          json({ items: [album(1), album(2)], next_cursor: "c2" }),
        );
      const last = json({ items: [album(3), album(4)], next_cursor: null });
      return finalPage ? finalPage.then(() => last) : Promise.resolve(last);
    }
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, element, requests, posts };
}

/** Lets the work the page queued after its last render run, so "nothing moved" is not read too early. */
const settled = async () => {
  for (let frame = 0; frame < 3; frame += 1)
    await new Promise((resolve) => requestAnimationFrame(resolve));
};

const options = () => [
  ...document.querySelectorAll<HTMLElement>('[role="option"]'),
];
// By position, not by label: tiles whose previews are unavailable share theirs.
const optionAt = (index: number) => page.getByRole("option").nth(index);
const timeline = () => document.querySelector('[aria-label="Photo timeline"]');
const albumsRegion = () =>
  document.querySelector<HTMLElement>('section[aria-label="Albums"]');
const navButton = (label: string) =>
  [
    ...document.querySelectorAll<HTMLButtonElement>(
      'nav[aria-label="Photos sections"] button',
    ),
  ].find((candidate) => candidate.textContent.trim() === label);

/** Tabs on through the album tiles (each is a button now) to "Show more albums". */
async function tabToShowMore(): Promise<void> {
  for (let stop = 0; stop < 15; stop += 1) {
    if (document.activeElement?.textContent.trim() === "Show more albums")
      return;
    await userEvent.tab();
  }
}

describe("Albums at desktop width", () => {
  it("keyboard_reaches_nav_and_show_more", async () => {
    await openAt(1280, "/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });

    for (const label of [
      "Timeline",
      "Favourites",
      "Archive",
      "Map",
      "+",
      "All albums",
      "Phone backups",
    ]) {
      await userEvent.tab();
      expect(document.activeElement?.textContent.trim()).toBe(label);
    }
    await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe(
      "Album from assistant",
    );
    await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe("New album");
    await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe("My albums");
    await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe("Shared with me");
    await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe("Shared links");
    const tiles = document.querySelectorAll("[data-album-id]");
    for (const tile of tiles) {
      await userEvent.tab();
      expect(document.activeElement).toBe(tile);
    }
    await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe("Show more albums");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 4");
    });
    expect(document.body.textContent).toContain("Album 1");
  });

  it("final_show_more_keeps_focus_in_albums", async () => {
    await openAt(1280, "/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await tabToShowMore();
    expect(document.activeElement?.textContent.trim()).toBe("Show more albums");

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 4");
    });
    expect(document.querySelector(".more")).toBeNull();
    const heading = document.querySelector("[data-albums-heading]");
    expect(heading).not.toBeNull();
    await waitFor(() => {
      expect(document.activeElement).toBe(heading);
    });
    expect(document.body.textContent).toContain("All albums shown");

    // Back from the page's first control is the sidebar.
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(
      document.activeElement?.closest("nav[aria-label='Photos sections']"),
    ).not.toBeNull();
  });

  it("final_show_more_does_not_steal_focus_after_moving_away", async () => {
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    await openAt(1280, "/albums", { finalPage: held });
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await tabToShowMore();
    expect(document.activeElement?.textContent.trim()).toBe("Show more albums");
    await userEvent.keyboard("{Enter}");
    navButton("All albums")?.focus();
    expect(document.activeElement).toBe(navButton("All albums"));

    release();

    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 4");
    });
    await settled();
    expect(document.activeElement).toBe(navButton("All albums"));
    expect(document.body.textContent).not.toContain("All albums shown");
  });

  it("back_to_albums_closes_viewer_and_page_is_interactive", async () => {
    const { ctx, requests } = await openAt(1280, "/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await userEvent.click(page.getByRole("button", { name: "Timeline" }));
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(optionAt(0));
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).not.toBeNull();
    });
    const active = timeline()?.getAttribute("aria-activedescendant");

    ctx.navigate("/albums");

    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    const region = albumsRegion();
    expect(region).not.toBeNull();
    expect(region?.closest("[inert]")).toBeNull();
    await waitFor(() => {
      expect(region?.contains(document.activeElement)).toBe(true);
    });
    // The closed viewer may have asked for its picture late; only the key's requests count.
    await settled();
    const fetched = requests.length;
    await userEvent.keyboard("{ArrowRight}");
    await settled();
    expect(timeline()?.getAttribute("aria-activedescendant")).toBe(active);
    expect(
      requests.slice(fetched).filter((path) => path.includes("/assets/")),
    ).toEqual([]);
    // Back from the page's first control is the sidebar.
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(
      document.activeElement?.closest("nav[aria-label='Photos sections']"),
    ).not.toBeNull();
    await userEvent.click(page.getByRole("button", { name: "Timeline" }));
    expect(ctx.calls.navigate.at(-1)?.path).toBe("/");
    expect(navButton("Timeline")?.getAttribute("aria-current")).toBe("page");
    expect(document.querySelector("dialog[open]")).toBeNull();
  });

  it("escape_on_albums_keeps_timeline_selection", async () => {
    const { ctx } = await openAt(1280);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(
      page.getByRole("button", { name: "Select", exact: true }),
    );
    await userEvent.click(optionAt(0));
    await userEvent.click(optionAt(1));
    const picked = () =>
      document.querySelectorAll('[role="option"][aria-selected="true"]').length;
    expect(picked()).toBe(2);

    ctx.navigate("/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await userEvent.keyboard("{Escape}");
    expect(timeline()?.contains(document.activeElement)).toBe(false);

    ctx.navigate("/");
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    expect(picked()).toBe(2);
  });

  it("create_album_with_keyboard", async () => {
    await openAt(1280, "/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });

    for (let stop = 0; stop < 9; stop += 1) await userEvent.tab();
    expect(document.activeElement?.textContent.trim()).toBe("New album");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).not.toBeNull();
    });
    expect(
      (document.activeElement as HTMLInputElement).labels?.[0]?.textContent,
    ).toBe("Title");
    await userEvent.keyboard("Summer{Enter}");

    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    await waitFor(() => {
      expect(
        document.activeElement?.matches("li > button[data-album-id]"),
      ).toBe(true);
    });
    const tile = document.activeElement;
    expect(tile?.textContent).toContain("Summer");
    expect(document.querySelector("li button")).toBe(tile);
    const status = [...document.querySelectorAll('[role="status"]')].find(
      (node) => node.closest("dialog") === null,
    );
    await waitFor(() => {
      expect(status?.textContent).toBe("Album created");
    });
  });

  it("albums_to_changed_view_loads_the_new_timeline", async () => {
    const { ctx, requests } = await openAt(1280);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });

    ctx.navigate("/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    ctx.navigate("/?view=favourites");

    const buckets = () =>
      requests.filter((path) => path === "/api/photos/v1/timeline/buckets");
    await waitFor(() => {
      expect(buckets()).toHaveLength(2);
    });
    await waitFor(() => {
      expect(
        document.querySelector('[aria-label="Loading Photos timeline"]'),
      ).toBeNull();
      expect(options()).toHaveLength(3);
    });
  });

  it("escape_while_pending_from_empty_state_keeps_focus", async () => {
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    await openAt(1280, "/albums", { empty: true, gate });
    await waitFor(() => {
      expect(document.body.textContent).toContain("No albums yet");
    });
    await userEvent.click(
      page
        .getByRole("region", { name: "Albums" })
        .getByRole("button", { name: "New album" }),
    );
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).not.toBeNull();
    });
    await userEvent.keyboard("Summer{Enter}");

    await userEvent.keyboard("{Escape}");

    expect(document.querySelector("dialog[open]")).not.toBeNull();
    expect(
      document
        .querySelector<HTMLButtonElement>("dialog[open] button:disabled")
        ?.textContent.trim(),
    ).toBe("Cancel");
    release();
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    await waitFor(() => {
      expect(
        document.activeElement?.matches("li > button[data-album-id]"),
      ).toBe(true);
    });
    expect(document.activeElement?.textContent).toContain("Summer");
  });

  describe("a create that outlives its dialog", () => {
    const created = (title: string, n = 9) =>
      new Response(
        JSON.stringify({ ...album(n), title, sort: "manual", revision: 1 }),
        {
          status: 201,
          headers: { "content-type": "application/json" },
        },
      );
    /** A create the test answers by hand, whenever it likes. */
    function held() {
      const answers: ((response: Response) => void)[] = [];
      return {
        create: () =>
          new Promise<Response>((resolve) => {
            answers.push(resolve);
          }),
        answer: (n: number, response: Response) => answers[n]?.(response),
      };
    }
    const dialogOpen = () => document.querySelector("dialog[open]");
    const status = () =>
      [...document.querySelectorAll('[role="status"]')].find(
        (node) => node.closest("dialog") === null,
      );
    const tiles = (title: string) =>
      [...document.querySelectorAll("li")].filter((li) =>
        li.textContent.includes(title),
      );

    /** Submits "Summer" and closes the dialog under the running create, as a second Escape does. */
    async function submitAndForceClose(create: () => Promise<Response>) {
      const app = await openAt(1280, "/albums", { create });
      await waitFor(() => {
        expect(document.body.textContent).toContain("Album 2");
      });
      await userEvent.click(
        page
          .getByRole("region", { name: "Albums" })
          .getByRole("button", { name: "New album" }),
      );
      await waitFor(() => {
        expect(dialogOpen()).not.toBeNull();
      });
      await userEvent.keyboard("Summer{Enter}");
      await waitFor(() => {
        expect(app.posts).toHaveLength(1);
      });
      await userEvent.keyboard("{Escape}{Escape}");
      // Escape no longer closes a dialog that is creating, so the test closes it itself, and waits
      // for the dialog's own `close` event, as a second Escape used to let it.
      const open = dialogOpen();
      if (open instanceof HTMLDialogElement) {
        const closed = new Promise<void>((resolve) => {
          open.addEventListener("close", () => {
            resolve();
          });
        });
        open.close();
        await closed;
      }
      await waitFor(() => {
        expect(dialogOpen()).toBeNull();
      });
      return app;
    }

    it("double_escape_while_pending_then_error_is_announced", async () => {
      const mock = held();
      await submitAndForceClose(mock.create);

      mock.answer(
        0,
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:internal",
            title: "Broke",
            status: 500,
          }),
          {
            status: 500,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );

      await waitFor(() => {
        expect(status()?.textContent).toBe("The album couldn't be created");
      });
      expect(dialogOpen()).toBeNull();
    });

    it("double_escape_while_pending_then_success_inserts_album", async () => {
      const mock = held();
      await submitAndForceClose(mock.create);
      const focused = document.activeElement;

      mock.answer(0, created("Summer"));

      await waitFor(() => {
        expect(tiles("Summer")).toHaveLength(1);
      });
      await waitFor(() => {
        expect(status()?.textContent).toBe("Album created");
      });
      expect(dialogOpen()).toBeNull();
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(document.activeElement).toBe(focused);
      expect(document.activeElement?.matches("[data-album-id]")).toBe(false);

      // The next dialog closed by Cancel gives focus back to its opener, not to that old tile.
      await userEvent.click(
        page
          .getByRole("region", { name: "Albums" })
          .getByRole("button", { name: "New album" }),
      );
      await waitFor(() => {
        expect(dialogOpen()).not.toBeNull();
      });
      await userEvent.keyboard("{Escape}");
      await waitFor(() => {
        expect(dialogOpen()).toBeNull();
      });
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(document.activeElement?.textContent.trim()).toBe("New album");
    });

    it("reopen_before_old_answer_keeps_new_session", async () => {
      const mock = held();
      const app = await submitAndForceClose(mock.create);

      await userEvent.click(
        page
          .getByRole("region", { name: "Albums" })
          .getByRole("button", { name: "New album" }),
      );
      await waitFor(() => {
        expect(dialogOpen()).not.toBeNull();
      });
      await userEvent.keyboard("Winter");
      mock.answer(0, created("Summer", 8));

      await waitFor(() => {
        expect(tiles("Summer")).toHaveLength(1);
      });
      expect(dialogOpen()).not.toBeNull();
      expect((document.activeElement as HTMLInputElement).value).toBe("Winter");
      await userEvent.keyboard("{Enter}");
      await waitFor(() => {
        expect(app.posts).toHaveLength(2);
      });
      expect(app.posts[1]?.title).toBe("Winter");
      expect(app.posts[1]?.key).not.toBe(app.posts[0]?.key);
      expect(dialogOpen()).not.toBeNull();
      mock.answer(1, created("Winter", 7));
      await waitFor(() => {
        expect(dialogOpen()).toBeNull();
      });
      expect(tiles("Winter")).toHaveLength(1);
    });
  });
});
