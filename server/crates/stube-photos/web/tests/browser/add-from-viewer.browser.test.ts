import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import { pageStatus } from "../status.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const id = (kind: string, n: number) =>
  `stube:photos:${kind}:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const tile = (n: number) => ({
  id: id("asset", n),
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});
const album = (n: number) => ({
  id: id("album", n),
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});
const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
    ...init,
  });
const problem = (title: string, status: number) =>
  new Response(
    JSON.stringify({ type: "urn:stube:problem:internal", title, status }),
    {
      status,
      headers: { "content-type": "application/problem+json" },
    },
  );

/** What one `POST /albums/{id}/assets` carried, exactly as it went over the wire. */
interface Sent {
  readonly path: string;
  readonly key: string | null;
  readonly body: string;
}
type Answer = (sent: Sent, count: number) => Response | Promise<Response>;

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

interface Options {
  readonly adds?: Answer;
  /** Answers `POST /assets/state`; `replace` serves other photos from then on. */
  readonly state?: (
    replace: (next: ReturnType<typeof tile>[]) => void,
  ) => Response | Promise<Response>;
  readonly session?: { kind: "user" | "link"; role: string };
}

async function start(width: number, { adds, session, state }: Options = {}) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    ...(session ? { session } : {}),
  });
  const requests: string[] = [];
  const sent: Sent[] = [];
  const creates: string[] = [];
  let shown = [tile(1), tile(2), tile(3)];
  let etag = 1;
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    requests.push(`${init?.method ?? "GET"} ${url.pathname}${url.search}`);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({
          buckets: [
            { key: "2026-07", count: shown.length, etag: `"b${String(etag)}"` },
          ],
        }),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(
        json(
          { items: shown },
          {
            headers: {
              "content-type": "application/json",
              etag: `"c${String(etag)}"`,
            },
          },
        ),
      );
    if (url.pathname === "/api/photos/v1/assets/state" && state)
      return Promise.resolve(
        state((next) => {
          shown = next;
          etag += 1;
        }),
      );
    if (
      /^\/api\/photos\/v1\/albums\/[^/]+\/assets$/.test(url.pathname) &&
      init?.method === "POST"
    ) {
      const one: Sent = {
        path: url.pathname,
        key: new Headers(init.headers).get("idempotency-key"),
        body: typeof init.body === "string" ? init.body : "",
      };
      sent.push(one);
      return Promise.resolve(
        (adds ?? (() => json({ added: [], skipped: [] })))(one, sent.length),
      );
    }
    if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
      creates.push(typeof init.body === "string" ? init.body : "");
      return Promise.resolve(
        json(
          {
            ...album(9),
            title: "Holiday",
            sort: "manual",
            revision: 1,
            created_at: "2026-07-12T10:00:00Z",
          },
          { status: 201 },
        ),
      );
    }
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(
        json({ items: [album(1), album(2)], next_cursor: null }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
  return {
    ctx,
    requests,
    sent,
    creates,
    /** Serves these photos from now on; the next revalidation sees them. */
    replaceTiles: (next: ReturnType<typeof tile>[]) => {
      shown = next;
      etag += 1;
    },
  };
}

const options = () => document.querySelectorAll<HTMLElement>('[role="option"]');
const listbox = () => screen.getByRole("listbox", { name: "Photo timeline" });
const addButton = () => screen.getByRole("button", { name: "Add to album" });
const picker = () => screen.getByRole("dialog", { name: "Add to album" });
const inPicker = (name: RegExp | string) =>
  within(picker()).getByRole("button", { name });
const dialogsOpen = () => document.querySelectorAll("dialog[open]").length;
const viewerDialog = () =>
  document.querySelector<HTMLElement>(
    "dialog[open].fullscreen, dialog.fullscreen[open]",
  );
/** What the viewer's own status region says. */
const viewerSays = () =>
  document.querySelector("dialog .state-notice")?.textContent ?? "";
const albumsHeading = () =>
  document.querySelector<HTMLElement>("[data-albums-heading]");
const settle = () => new Promise((resolve) => setTimeout(resolve, 150));
const QUOTED = /^"[^"]+"$/;
const assetBody = (n: number) => JSON.stringify({ assets: [id("asset", n)] });

/** Opens the viewer on the photo `n` (1-based) by keyboard, as a member would. */
async function openViewer(n: number) {
  await waitFor(() => {
    expect(options()).toHaveLength(3);
  });
  listbox().focus();
  await userEvent.keyboard("{ArrowRight}".repeat(n));
  await userEvent.keyboard("{Enter}");
  await waitFor(() => {
    expect(viewerDialog()).not.toBeNull();
  });
  await screen.findByRole("button", { name: "Close" });
}
/** Presses the trigger by keyboard and chooses Album 1. */
async function openPicker(n = 2) {
  await openViewer(n);
  addButton().focus();
  await userEvent.keyboard("{Enter}");
  await screen.findByRole("dialog", { name: "Add to album" });
  await userEvent.click(await screen.findByRole("radio", { name: /Album 1/ }));
}

describe.each([1280, 414])("Add to album from the viewer at %i px", (width) => {
  it("adds_the_photo_on_screen_by_keyboard_and_the_viewer_says_so_once", async () => {
    const { sent, requests } = await start(width, {
      adds: () => json({ added: [id("asset", 2)], skipped: [] }),
    });
    await openViewer(2);
    const trigger = addButton();
    // Reachable at this width: the whole button is inside the window.
    const box = trigger.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
    trigger.focus();

    await userEvent.keyboard("{Enter}");
    await userEvent.click(
      await screen.findByRole("radio", { name: /Album 1/ }),
    );
    await userEvent.click(inPicker("Add"));

    await waitFor(() => {
      expect(viewerSays()).toBe("Added 1 photo.");
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(addButton());
    });
    expect(dialogsOpen()).toBe(1);
    expect(sent).toHaveLength(1);
    expect(sent[0]?.path).toBe(
      `/api/photos/v1/albums/${id("album", 1).split(":").pop() ?? ""}/assets`,
    );
    expect(sent[0]?.body).toBe(assetBody(2));
    expect(sent[0]?.key).toMatch(QUOTED);
    expect(
      requests.filter((request) => request.includes("include_hidden")),
    ).toEqual([]);
    // The viewer is still on the same photo.
    expect(viewerDialog()?.getAttribute("aria-describedby")).not.toBeNull();
    expect(
      document.querySelector("dialog [id$=-description]")?.textContent,
    ).toContain("2 of 3");
  });

  it("cancel_and_escape_close_only_the_picker_and_give_focus_back_to_the_trigger", async () => {
    await start(width);
    await openPicker();

    await userEvent.click(inPicker("Cancel"));
    await waitFor(() => {
      expect(dialogsOpen()).toBe(1);
    });
    expect(document.activeElement).toBe(addButton());

    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Add to album" });
    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(dialogsOpen()).toBe(1);
    });
    expect(document.activeElement).toBe(addButton());
    expect(
      document.querySelector("dialog [id$=-description]")?.textContent,
    ).toContain("2 of 3");
  });

  it("arrow_keys_in_the_picker_do_not_move_the_viewer_to_another_photo", async () => {
    const { sent } = await start(width);
    await openPicker(2);
    screen.getByRole("radio", { name: /Album 1/ }).focus();

    await userEvent.keyboard("{ArrowDown}{ArrowRight}{ArrowLeft}");

    await settle();
    expect(
      document.querySelector("dialog [id$=-description]")?.textContent,
    ).toContain("2 of 3");
    expect(sent).toHaveLength(0);
    expect(dialogsOpen()).toBe(2);
  });

  it.each([
    ["a_5xx", () => problem("Down", 503)],
    ["no_answer", () => Promise.reject(new TypeError("offline"))],
  ])(
    "a_failed_add_after_%s_keeps_focus_on_retry_and_the_retry_repeats_key_and_bytes",
    async (_name, failure) => {
      const { sent } = await start(width, {
        adds: (_, count) =>
          count === 1
            ? failure()
            : json({ added: [id("asset", 2)], skipped: [] }),
      });
      await openPicker(2);

      await userEvent.click(inPicker("Add"));

      await within(picker()).findByText("The photos couldn't be added");
      await waitFor(() => {
        expect(document.activeElement).toBe(inPicker("Retry"));
      });
      await userEvent.click(inPicker("Retry"));

      await waitFor(() => {
        expect(viewerSays()).toBe("Added 1 photo.");
      });
      expect(sent).toHaveLength(2);
      expect(sent[0]?.key).toMatch(QUOTED);
      expect(sent[1]?.key).toBe(sent[0]?.key);
      expect(sent[0]?.body).toBe(assetBody(2));
      expect(sent[1]?.body).toBe(sent[0]?.body);
    },
  );

  it("create_then_add_posts_one_album_even_when_the_add_is_retried", async () => {
    const { sent, creates } = await start(width, {
      adds: (_, count) =>
        count === 1
          ? problem("Down", 503)
          : json({ added: [id("asset", 2)], skipped: [] }),
    });
    await openViewer(2);
    addButton().focus();
    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Add to album" });
    await userEvent.click(
      await within(picker()).findByRole("button", { name: "New album" }),
    );
    await userEvent.type(
      await screen.findByRole("textbox", { name: /Title/ }),
      "Holiday",
    );
    await userEvent.click(screen.getByRole("button", { name: "Create album" }));
    await within(picker()).findByText("The photos couldn't be added");

    await userEvent.click(inPicker("Retry"));

    await waitFor(() => {
      expect(viewerSays()).toBe("Added 1 photo.");
    });
    expect(creates).toHaveLength(1);
    expect(sent).toHaveLength(2);
    expect(sent[1]?.key).toBe(sent[0]?.key);
    expect(sent[1]?.body).toBe(sent[0]?.body);
  });

  it("the_photo_going_away_closes_the_picker_with_the_viewer_and_sends_nothing", async () => {
    const { replaceTiles, sent } = await start(width);
    await openPicker(2);

    // The photo on screen is gone from the library: the viewer closes, and the picker with it.
    replaceTiles([tile(1), tile(3)]);
    window.dispatchEvent(new Event("focus"));

    await waitFor(() => {
      expect(dialogsOpen()).toBe(0);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(listbox());
    });
    await settle();
    expect(document.activeElement).toBe(listbox());
    expect(sent).toHaveLength(0);
    expect(pageStatus().textContent).not.toContain("Added");
  });

  it("the_viewer_moving_on_to_another_photo_closes_the_picker_and_sends_nothing", async () => {
    let release: (response: Response) => void = () => undefined;
    const held = new Promise<Response>((resolve) => {
      release = resolve;
    });
    const { sent } = await start(width, {
      state: (replace) => {
        void held.then(() => {
          replace([tile(1), tile(3)]);
        });
        return held;
      },
    });
    await openViewer(2);
    // Archiving the photo takes it out of this view; the write is still on its way.
    await userEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Archive",
      }),
    );
    addButton().focus();
    await userEvent.keyboard("{Enter}");
    await userEvent.click(
      await screen.findByRole("radio", { name: /Album 1/ }),
    );

    release(json({ results: [{ id: id("asset", 2), status: "updated" }] }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    await settle();
    expect(dialogsOpen()).toBe(1);
    expect(
      document.querySelector("dialog [id$=-description]")?.textContent,
    ).toContain("2 of 2");
    expect(viewerDialog()?.contains(document.activeElement)).toBe(true);
    expect(sent).toHaveLength(0);
  });

  it("arrow_up_and_down_move_between_the_albums_and_the_viewer_stays_on_the_photo", async () => {
    const { sent } = await start(width);
    await openPicker(2);
    const first = screen.getByRole("radio", { name: /Album 1/ });
    const second = screen.getByRole("radio", { name: /Album 2/ });
    first.focus();

    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(second);
    expect(picker().contains(document.activeElement)).toBe(true);
    await userEvent.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(first);

    await settle();
    expect(
      document.querySelector("dialog [id$=-description]")?.textContent,
    ).toContain("2 of 3");
    expect(dialogsOpen()).toBe(2);
    expect(sent).toHaveLength(0);
  });

  it("leaving_for_albums_closes_both_dialogs_and_a_late_answer_changes_nothing", async () => {
    let release: (response: Response) => void = () => undefined;
    const held = new Promise<Response>((resolve) => {
      release = resolve;
    });
    const { ctx, sent } = await start(width, { adds: () => held });
    await openPicker(2);
    await userEvent.click(inPicker("Add"));
    await waitFor(() => {
      expect(sent).toHaveLength(1);
    });

    ctx.navigate("/albums");

    await waitFor(() => {
      expect(dialogsOpen()).toBe(0);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(albumsHeading());
    });
    release(json({ added: [id("asset", 2)], skipped: [] }));
    await settle();
    expect(document.activeElement).toBe(albumsHeading());
    expect(pageStatus().textContent).not.toContain("Added");
    expect(sent).toHaveLength(1);
  });
});

describe("Add to album is not offered without albums", () => {
  it.each([
    ["a_link", { kind: "link" as const, role: "viewer" }],
    ["a_guest", { kind: "user" as const, role: "guest" }],
  ])("%s_never_sees_it_and_nothing_reads_albums", async (_name, session) => {
    const { requests } = await start(1280, { session });
    await openViewer(2);

    expect(screen.queryByRole("button", { name: "Add to album" })).toBeNull();
    expect(requests.filter((request) => request.includes("/albums"))).toEqual(
      [],
    );
  });
});
