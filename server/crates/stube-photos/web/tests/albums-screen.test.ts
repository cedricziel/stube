import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { pageStatus } from "./status.ts";
import { createTestContext } from "@stube/sdk/testing";
import type { TestContext } from "@stube/sdk/testing";
import { mount } from "../src/index.ts";

const asset = (n: number) => `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const album = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: asset(n),
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
  ...extra,
});

const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json" }, ...init });
const problem = (title: string, status: number, type = "urn:stube:problem:internal") =>
  new Response(JSON.stringify({ type, title, status }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

const mounted: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

interface Options {
  readonly session?: { kind: "user" | "link"; role: string };
  readonly albums?: (url: URL, count: number) => Response | Promise<Response>;
}

function open(path: string, options: Options = {}) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx: TestContext = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: path,
    ...(options.session
      ? { session: { kind: options.session.kind, role: options.session.role } }
      : {}),
  });
  const requests: string[] = [];
  let albumCalls = 0;
  ctx.api.fetch = (target) => {
    const url = new URL(target, "http://stube.test");
    requests.push(`${url.pathname}${url.search}`);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count: 1, etag: '"b"' }] }, { headers: { "content-type": "application/json", etag: '"l"' } }),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(
        json(
          { items: [{ id: asset(1), taken_local: "2026-07-12T10:00:00", w: 1200, h: 800, kind: "photo", favourite: false, thumbhash: null, thumb_v: "v1" }] },
          { headers: { "content-type": "application/json", etag: '"c"' } },
        ),
      );
    if (url.pathname === "/api/photos/v1/albums") {
      albumCalls += 1;
      return Promise.resolve(options.albums?.(url, albumCalls) ?? json({ items: [], next_cursor: null }));
    }
    return Promise.resolve(new Response(null, { status: 404 }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  const albumRequests = () => requests.filter((request) => request.startsWith("/api/photos/v1/albums"));
  return { element, ctx, requests, albumRequests };
}

const pageOf = (items: unknown[], next: string | null = null) => json({ items, next_cursor: next });
const nav = () => screen.getByRole("navigation", { name: "Photos sections" });

describe("Albums screen", () => {
  it("albums_route_shows_albums", async () => {
    const app = open("/albums", { albums: () => pageOf([album(1), album(2)]) });

    expect(await screen.findByRole("heading", { name: "Albums" })).not.toBeNull();
    expect(await screen.findByText("Album 1")).not.toBeNull();
    expect(screen.getByText("Album 2")).not.toBeNull();
    expect(app.albumRequests()).toEqual(["/api/photos/v1/albums?filter=owned"]);
    expect(screen.queryByRole("listbox", { name: "Photo timeline" })).toBeNull();
    expect(app.requests.some((request) => request.includes("timeline"))).toBe(false);
  });

  it("nav_sets_route_and_marks_current", async () => {
    const app = open("/", { albums: () => pageOf([album(1)]) });
    await screen.findByRole("listbox", { name: "Photo timeline" });
    expect(within(nav()).getByRole("button", { name: "Timeline" }).getAttribute("aria-current")).toBe("page");
    expect(within(nav()).getByRole("button", { name: "Albums" }).getAttribute("aria-current")).toBeNull();

    await fireEvent.click(within(nav()).getByRole("button", { name: "Albums" }));

    expect(app.ctx.calls.navigate).toEqual([{ path: "/albums", replace: false }]);
    await screen.findByText("Album 1");
    expect(within(nav()).getByRole("button", { name: "Albums" }).getAttribute("aria-current")).toBe("page");
    expect(within(nav()).getByRole("button", { name: "Timeline" }).getAttribute("aria-current")).toBeNull();

    await fireEvent.click(within(nav()).getByRole("button", { name: "Timeline" }));

    expect(app.ctx.calls.navigate.at(-1)).toEqual({ path: "/", replace: false });
    await screen.findByRole("listbox", { name: "Photo timeline" });
    expect(within(nav()).getByRole("button", { name: "Timeline" }).getAttribute("aria-current")).toBe("page");
  });

  it("no_albums_nav_for_link_sessions", async () => {
    open("/", { session: { kind: "link", role: "member" } });
    await screen.findByRole("listbox", { name: "Photo timeline" });

    expect(screen.queryByRole("navigation", { name: "Photos sections" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Albums" })).toBeNull();
  });

  it("guest_has_no_albums_nav", async () => {
    open("/", { session: { kind: "user", role: "guest" } });
    await screen.findByRole("listbox", { name: "Photo timeline" });

    expect(screen.queryByRole("navigation", { name: "Photos sections" })).toBeNull();
  });

  it("direct_albums_entry_for_link_session_shows_timeline", async () => {
    const app = open("/albums", { session: { kind: "link", role: "member" } });

    await screen.findByRole("listbox", { name: "Photo timeline" });
    expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: true }]);
    expect(app.albumRequests()).toEqual([]);
    expect(screen.queryByRole("heading", { name: "Albums" })).toBeNull();
  });

  it("direct_albums_entry_for_guest_shows_timeline", async () => {
    const app = open("/albums", { session: { kind: "user", role: "guest" } });

    await screen.findByRole("listbox", { name: "Photo timeline" });
    expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: true }]);
    expect(app.albumRequests()).toEqual([]);
  });

  it("loading_empty_and_error_states", async () => {
    let release: (response: Response) => void = () => undefined;
    const pending = new Promise<Response>((resolve) => {
      release = resolve;
    });
    open("/albums", { albums: () => pending });

    const region = await screen.findByRole("region", { name: "Albums" });
    expect(region.getAttribute("aria-busy")).toBe("true");
    expect(within(region).getByRole("progressbar")).not.toBeNull();

    release(pageOf([]));
    expect(await screen.findByText("No albums yet")).not.toBeNull();
    expect(region.getAttribute("aria-busy")).not.toBe("true");
  });

  it("error_shows_the_problem", async () => {
    open("/albums", {
      albums: () => problem("Library too large", 503, "urn:stube:problem:photos:library-too-large"),
    });

    expect(await screen.findByText("Library too large")).not.toBeNull();
  });

  it("retry_after_error_loads", async () => {
    const app = open("/albums", {
      albums: (_url, count) => (count === 1 ? problem("Something broke", 500) : pageOf([album(1)])),
    });

    await screen.findByText("Something broke");
    await fireEvent.click(screen.getByRole("button", { name: /retry|try again/i }));

    expect(await screen.findByText("Album 1")).not.toBeNull();
    expect(app.albumRequests()).toHaveLength(2);
  });

  it("show_more_appends_next_page", async () => {
    const app = open("/albums", {
      albums: (url) => (url.searchParams.get("cursor") === "c2" ? pageOf([album(2)]) : pageOf([album(1)], "c2")),
    });

    await screen.findByText("Album 1");
    await fireEvent.click(screen.getByRole("button", { name: "Show more albums" }));

    expect(await screen.findByText("Album 2")).not.toBeNull();
    expect(screen.getByText("Album 1")).not.toBeNull();
    expect(app.albumRequests()).toEqual([
      "/api/photos/v1/albums?filter=owned",
      "/api/photos/v1/albums?filter=owned&cursor=c2",
    ]);
    expect(screen.queryByRole("button", { name: "Show more albums" })).toBeNull();
  });

  it("show_more_failure_keeps_tiles", async () => {
    const app = open("/albums", {
      albums: (url, count) =>
        url.searchParams.get("cursor") === null
          ? pageOf([album(1)], "c2")
          : count === 2
            ? problem("Something broke", 500)
            : pageOf([album(2)]),
    });

    await screen.findByText("Album 1");
    await fireEvent.click(screen.getByRole("button", { name: "Show more albums" }));

    await screen.findByText("Something broke");
    expect(screen.getByText("Album 1")).not.toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Show more albums" }));

    expect(await screen.findByText("Album 2")).not.toBeNull();
    expect(app.albumRequests()).toHaveLength(3);
    expect(screen.queryByText("Something broke")).toBeNull();
  });

  it("cover_or_placeholder_and_count", async () => {
    open("/albums", {
      albums: () => pageOf([album(1), album(3), album(5, { cover: null, count: 0, title: "Empty one" })]),
    });

    const covered = (await screen.findByText("Album 3")).closest("li");
    const bare = screen.getByText("Empty one").closest("li");
    const image = covered?.querySelector("img");
    expect(new URL(image?.getAttribute("src") ?? "", "http://stube.test").pathname).toBe(
      "/api/photos/v1/assets/00000000-0000-7000-8000-000000000003/thumbnail/thumb",
    );
    expect(image?.getAttribute("src")).not.toContain("?");
    expect(image?.getAttribute("alt")).toBe("");
    expect(bare?.querySelector("img")).toBeNull();
    expect(within(screen.getByText("Album 1").closest("li") as HTMLElement).getByText("1 item")).not.toBeNull();
    expect(within(covered as HTMLElement).getByText("3 items")).not.toBeNull();
    expect(within(bare as HTMLElement).getByText("0 items")).not.toBeNull();
  });

  it("timeline_state_survives_albums_round_trip", async () => {
    const app = open("/", { albums: () => pageOf([album(1)]) });
    const timeline = await screen.findByRole("listbox", { name: "Photo timeline" });
    await waitFor(() => {
      expect(app.element.querySelector('[data-month-key="2026-07"]')?.getAttribute("data-loaded")).toBe("true");
    });
    const timelineRequests = () => app.requests.filter((request) => request.includes("timeline")).length;
    const before = timelineRequests();

    app.ctx.navigate("/albums");
    await screen.findByText("Album 1");
    expect(screen.queryByRole("listbox", { name: "Photo timeline" })).toBeNull();
    expect(timeline.isConnected).toBe(true);

    app.ctx.navigate("/");
    expect(await screen.findByRole("listbox", { name: "Photo timeline" })).toBe(timeline);
    expect(app.element.querySelector('[data-month-key="2026-07"]')?.getAttribute("data-loaded")).toBe("true");
    expect(timelineRequests()).toBe(before);
  });

  it("show_more_failure_is_announced", async () => {
    open("/albums", {
      albums: (url) => (url.searchParams.get("cursor") === null ? pageOf([album(1)], "c2") : problem("Something broke", 500)),
    });
    await screen.findByText("Album 1");
    expect(pageStatus().textContent).toBe("");

    await fireEvent.click(screen.getByRole("button", { name: "Show more albums" }));

    await screen.findByText("Something broke");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("Couldn't load more albums");
    });
  });
});
