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
const album = (n: number, title = `Album ${String(n)}`) => ({
  id: id("album", n),
  title,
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
const problem = (
  title: string,
  status: number,
  type = "urn:stube:problem:internal",
) =>
  new Response(JSON.stringify({ type, title, status }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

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
  readonly session?: { kind: "user" | "link"; role: string };
  readonly tiles?: number;
}

async function start(
  width: number,
  { adds, session, tiles = 3 }: Options = {},
) {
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
  let shown = Array.from({ length: tiles }, (_, n) => tile(n + 1));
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
            ...album(9, "Holiday"),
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
const selectButton = () => screen.getByRole("button", { name: "Select" });
/** "Add to album" in the bar, or "More" when a narrow bar keeps it there. */
const addButton = () =>
  screen.queryByRole("button", { name: "Add to album" }) ??
  screen.getByRole("button", { name: "More" });
async function pressAdd() {
  // The bar settles what goes into "More" once it has been measured.
  await new Promise((done) =>
    requestAnimationFrame(() => requestAnimationFrame(done)),
  );
  const shown = addButton();
  await userEvent.click(shown);
  if (shown.textContent.trim() === "More")
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Add to album" }),
    );
}
const selecting = () =>
  screen.queryByRole("toolbar", { name: "Selection" }) !== null;
const picker = () => screen.getByRole("dialog", { name: "Add to album" });
const inPicker = (name: RegExp | string) =>
  within(picker()).getByRole("button", { name });
const listbox = () => screen.getByRole("listbox", { name: "Photo timeline" });
// Tiles taken in the same minute can share a label as their previews fail.
const optionAt = (index: number) =>
  page
    .getByRole("listbox", { name: "Photo timeline" })
    .getByRole("option")
    .nth(index);
const dialogsOpen = () => document.querySelectorAll("dialog[open]").length;

/** Select mode with the first `count` photos picked. */
async function select(count: number) {
  await waitFor(() => {
    expect(options().length).toBeGreaterThanOrEqual(count);
  });
  await userEvent.click(selectButton());
  for (let n = 0; n < count; n++) {
    await optionAt(n).click();
  }
  await waitFor(() => {
    expect(pageStatus().textContent).toBe(`${String(count)} selected`);
  });
}
async function openPicker(count = 2) {
  await select(count);
  await pressAdd();
  await screen.findByRole("dialog", { name: "Add to album" });
  await userEvent.click(await screen.findByRole("radio", { name: /Album 1/ }));
}
const sortedBody = (ns: number[]) =>
  JSON.stringify({ assets: ns.map((n) => id("asset", n)).sort() });
const QUOTED = /^"[^"]+"$/;
const noHidden = (requests: readonly string[]) => {
  expect(
    requests.filter((request) => request.includes("include_hidden")),
  ).toEqual([]);
};

describe.each([1280, 414])(
  "Add to album from the selection at %i px",
  (width) => {
    it("adds_the_selection_and_ends_select_mode_with_the_news", async () => {
      const { ctx, sent, requests } = await start(width, {
        adds: () =>
          json({ added: [id("asset", 1), id("asset", 2)], skipped: [] }),
      });
      await openPicker(2);

      await userEvent.click(inPicker("Add"));

      await waitFor(() => {
        expect(ctx.calls.toast.map((toast) => toast.message)).toEqual([
          "Added 2 photos.",
        ]);
      });
      expect(dialogsOpen()).toBe(0);
      expect(sent).toHaveLength(1);
      expect(sent[0]?.path).toBe(
        `/api/photos/v1/albums/${id("album", 1).split(":").pop() ?? ""}/assets`,
      );
      expect(sent[0]?.body).toBe(sortedBody([1, 2]));
      expect(sent[0]?.key).toMatch(QUOTED);
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      expect(screen.queryByRole("button", { name: "Add to album" })).toBeNull();
      await waitFor(() => {
        expect(document.activeElement).toBe(listbox());
      });
      noHidden(requests);
    });

    it("cancel_and_escape_return_focus_to_add_to_album_and_keep_the_selection", async () => {
      await start(width);
      await openPicker(2);

      await userEvent.click(inPicker("Cancel"));

      await waitFor(() => {
        expect(dialogsOpen()).toBe(0);
      });
      expect(document.activeElement).toBe(addButton());
      expect(selecting()).toBe(true);
      expect(pageStatus().textContent).toBe("2 selected");

      await pressAdd();
      await screen.findByRole("dialog", { name: "Add to album" });
      await userEvent.keyboard("{Escape}");

      await waitFor(() => {
        expect(dialogsOpen()).toBe(0);
      });
      expect(document.activeElement).toBe(addButton());
      expect(selecting()).toBe(true);
      expect(options().length).toBeGreaterThan(0);
      expect(
        document.querySelectorAll('[role="option"][aria-selected="true"]'),
      ).toHaveLength(2);
    });

    it.each([
      ["a_5xx", () => problem("Down", 503)],
      ["no_answer", () => Promise.reject(new TypeError("offline"))],
    ])(
      "a_failed_add_after_%s_keeps_focus_on_retry_and_the_retry_repeats_key_and_bytes",
      async (_name, failure) => {
        const { ctx, sent } = await start(width, {
          adds: (_, count) =>
            count === 1
              ? failure()
              : json({ added: [id("asset", 1), id("asset", 2)], skipped: [] }),
        });
        await openPicker(2);

        await userEvent.click(inPicker("Add"));

        await within(picker()).findByText("The photos couldn't be added");
        await waitFor(() => {
          expect(document.activeElement).toBe(inPicker("Retry"));
        });
        expect(pageStatus().textContent).toBe("2 selected");
        expect(selecting()).toBe(true);

        await userEvent.click(inPicker("Retry"));

        await waitFor(() => {
          expect(ctx.calls.toast.map((toast) => toast.message)).toEqual([
            "Added 2 photos.",
          ]);
        });
        expect(sent).toHaveLength(2);
        expect(sent[0]?.key).toMatch(QUOTED);
        expect(sent[1]?.key).toBe(sent[0]?.key);
        expect(sent[0]?.body).toBe(sortedBody([1, 2]));
        expect(sent[1]?.body).toBe(sent[0]?.body);
      },
    );

    it("a_refused_add_keeps_the_picker_and_the_next_add_renews_the_key", async () => {
      const { ctx, sent } = await start(width, {
        adds: (_, count) =>
          count === 1
            ? problem("Too many photos", 400, "urn:stube:problem:validation")
            : json({ added: [id("asset", 1), id("asset", 2)], skipped: [] }),
      });
      await openPicker(2);
      await userEvent.click(inPicker("Add"));
      await within(picker()).findByText("Too many photos");
      await waitFor(() => {
        expect(inPicker("Add").getAttribute("aria-disabled")).toBeNull();
      });

      await userEvent.click(inPicker("Add"));

      await waitFor(() => {
        expect(ctx.calls.toast.map((toast) => toast.message)).toEqual([
          "Added 2 photos.",
        ]);
      });
      expect(sent).toHaveLength(2);
      expect(sent[1]?.key).not.toBe(sent[0]?.key);
      expect(sent[1]?.body).toBe(sent[0]?.body);
    });

    it("create_then_add_posts_one_album_even_when_the_add_is_retried", async () => {
      const { ctx, sent, creates } = await start(width, {
        adds: (_, count) =>
          count === 1
            ? problem("Down", 503)
            : json({ added: [id("asset", 1), id("asset", 2)], skipped: [] }),
      });
      await select(2);
      await pressAdd();
      await screen.findByRole("dialog", { name: "Add to album" });
      await userEvent.click(
        await within(picker()).findByRole("button", { name: "New album" }),
      );
      await userEvent.type(
        await screen.findByRole("textbox", { name: /Title/ }),
        "Holiday",
      );
      await userEvent.click(
        screen.getByRole("button", { name: "Create album" }),
      );
      await within(picker()).findByText("The photos couldn't be added");

      await userEvent.click(inPicker("Retry"));

      await waitFor(() => {
        expect(ctx.calls.toast.map((toast) => toast.message)).toEqual([
          "Added 2 photos.",
        ]);
      });
      expect(creates).toHaveLength(1);
      expect(sent).toHaveLength(2);
      expect(sent[0]?.path).toContain(id("album", 9).split(":").pop() ?? "");
      expect(sent[1]?.key).toBe(sent[0]?.key);
      expect(sent[1]?.body).toBe(sent[0]?.body);
    });

    it("leaving_for_albums_closes_the_picker_and_a_late_answer_changes_nothing", async () => {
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
      release(json({ added: [id("asset", 1), id("asset", 2)], skipped: [] }));
      await new Promise((resolve) => setTimeout(resolve, 100));
      expect(sent).toHaveLength(1);
      expect(pageStatus().textContent).not.toContain("Added");
      expect(ctx.calls.toast).toEqual([]);
      expect(dialogsOpen()).toBe(0);
    });

    it("a_selection_that_changes_under_the_picker_closes_it_and_sends_nothing", async () => {
      const { replaceTiles, sent } = await start(width);
      await openPicker(2);

      // The photo is gone from the library; the next revalidation drops it from the selection.
      replaceTiles([tile(2), tile(3)]);
      window.dispatchEvent(new Event("focus"));

      await waitFor(() => {
        expect(dialogsOpen()).toBe(0);
      });
      expect(sent).toHaveLength(0);
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
  },
);

const albumsHeading = () =>
  document.querySelector<HTMLElement>("[data-albums-heading]");
const settle = () => new Promise((resolve) => setTimeout(resolve, 150));

describe.each([1280, 414])(
  "Focus after the picker is closed for the member at %i px",
  (width) => {
    it("leaving_for_albums_with_the_picker_open_puts_focus_on_the_albums_heading", async () => {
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
      expect(albumsHeading()).not.toBeNull();
      // The answer of the add that was left behind says nothing and moves nothing.
      release(json({ added: [id("asset", 1), id("asset", 2)], skipped: [] }));
      await settle();
      expect(document.activeElement).toBe(albumsHeading());
      expect(pageStatus().textContent).not.toContain("Added");
      expect(ctx.calls.toast).toEqual([]);
      expect(sent).toHaveLength(1);

      // And again when the route comes back through the history: the timeline is as it was left.
      ctx.navigate("/");
      await waitFor(() => {
        expect(addButton()).not.toBeNull();
      });
      await pressAdd();
      await screen.findByRole("dialog", { name: "Add to album" });
      ctx.navigate("/albums");
      await waitFor(() => {
        expect(dialogsOpen()).toBe(0);
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(albumsHeading());
      });
    });

    it("a_refresh_that_drops_every_selected_photo_closes_the_picker_and_focuses_the_grid", async () => {
      const { ctx, replaceTiles, sent } = await start(width);
      await openPicker(2);

      replaceTiles([tile(3)]);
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
      expect(ctx.calls.toast).toEqual([]);
    });

    it("a_refresh_that_drops_some_selected_photos_leaves_focus_on_the_trigger", async () => {
      const { replaceTiles, sent } = await start(width);
      await openPicker(2);

      replaceTiles([tile(2), tile(3)]);
      window.dispatchEvent(new Event("focus"));

      await waitFor(() => {
        expect(dialogsOpen()).toBe(0);
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(addButton());
      });
      await settle();
      expect(document.activeElement).toBe(addButton());
      expect(sent).toHaveLength(0);
    });
  },
);

describe("Add to album is not offered without albums", () => {
  it.each([
    ["a_link", { kind: "link" as const, role: "viewer" }],
    ["a_guest", { kind: "user" as const, role: "guest" }],
  ])("%s_never_sees_it_and_nothing_reads_albums", async (_name, session) => {
    const { requests } = await start(1280, { session });
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    const toggle = screen.queryByRole("button", { name: "Select" });
    if (toggle) {
      await userEvent.click(toggle);
      await optionAt(0).click();
    }

    expect(screen.queryByRole("button", { name: "Add to album" })).toBeNull();
    expect(requests.filter((request) => request.includes("/albums"))).toEqual(
      [],
    );
  });
});
