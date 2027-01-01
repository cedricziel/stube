import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, within, waitFor } from "@testing-library/svelte";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  album,
  detailOf,
  json,
  open,
  photoLabel,
  problem,
} from "./albums-helpers.ts";

beforeAll(polyfillDialog);

const UUID = "00000000-0000-7000-8000-000000000007";
const ASSET = `stube:photos:asset:${UUID}`;
const ASSET_PATH = `/api/photos/v1/assets/${UUID}`;
const taken = "2026-07-12 10:00:00.0";
const details = (extra: object = {}) =>
  json({
    id: ASSET,
    kind: "photo",
    file_name: "beach.jpg",
    taken_local: taken,
    tz_offset_min: 0,
    sources: { taken: "exif" },
    camera: {
      make: null,
      model: null,
      lens: null,
      f_number: null,
      exposure_s: null,
      iso: null,
      focal_mm: null,
    },
    description: null,
    width: 1200,
    height: 800,
    duration_ms: null,
    ...extra,
  });
const reads = (app: ReturnType<typeof open>, prefix: string) =>
  app.requests.filter((request) => request.startsWith(prefix));
const asset = (answer: () => Response) => (url: URL) =>
  url.pathname === ASSET_PATH ? answer() : undefined;

describe("The canonical asset route", () => {
  it("canonical_asset_route_opens_the_viewer", async () => {
    const app = open(`/asset/${encodeURIComponent(ASSET)}`, {
      other: asset(() => details()),
    });

    const viewer = await screen.findByRole("dialog", {
      name: photoLabel(taken),
    });

    expect(reads(app, ASSET_PATH)).toEqual([ASSET_PATH]);
    expect(
      within(viewer).getByRole("button", { name: /^Info/ }),
    ).not.toBeNull();
    expect(
      within(viewer).queryByRole("button", { name: /favourite/i }),
    ).toBeNull();
    expect(
      within(viewer).queryByRole("button", { name: /archive/i }),
    ).toBeNull();
  });

  it.each([
    [true, 1],
    [false, 0],
  ])(
    "asset_route_with_motion_%s_offers_%i_play_buttons",
    async (has_motion, count) => {
      open(`/asset/${encodeURIComponent(ASSET)}`, {
        other: asset(() => details({ has_motion })),
      });

      const viewer = await screen.findByRole("dialog", {
        name: photoLabel(taken),
      });

      expect(
        within(viewer).queryAllByRole("button", { name: "Play Live Photo" }),
      ).toHaveLength(count);
    },
  );

  it("asset_route_says_when_the_date_is_only_the_file's", async () => {
    const undated = {
      taken_at: "2026-12-29T07:52:02Z",
      sources: { taken: "file-time" },
    };
    open(`/asset/${encodeURIComponent(ASSET)}`, {
      other: asset(() => details(undated)),
    });

    expect(
      await screen.findByRole("dialog", { name: /^Photo, file from .*2026/ }),
    ).not.toBeNull();
  });

  it("closing_the_asset_route_returns_to_the_timeline", async () => {
    const app = open(`/asset/${encodeURIComponent(ASSET)}`, {
      other: asset(() => details()),
    });
    const dialog = await screen.findByRole("dialog", {
      name: photoLabel(taken),
    });

    await fireEvent.keyDown(dialog, { key: "Escape" });

    await waitFor(() => {
      expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: true }]);
    });
  });

  it.each([403, 404])("asset_route_not_available_for_%i", async (status) => {
    open(`/asset/${encodeURIComponent(ASSET)}`, {
      other: asset(() =>
        problem("Not found", status, "urn:stube:problem:not-found"),
      ),
    });

    expect(
      await screen.findByText("This photo isn't available"),
    ).not.toBeNull();

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a_failed_read_offers_try_again_and_is_not_called_unavailable", async () => {
    let calls = 0;
    const app = open(`/asset/${encodeURIComponent(ASSET)}`, {
      other: asset(() =>
        ++calls === 1
          ? problem("The photo could not be loaded", 500)
          : details(),
      ),
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Try again" }),
    );

    expect(
      await screen.findByRole("dialog", { name: photoLabel(taken) }),
    ).not.toBeNull();
    expect(reads(app, ASSET_PATH)).toHaveLength(2);
  });

  it.each([
    [
      "another module's id",
      `/asset/${encodeURIComponent(`stube:files:file:${UUID}`)}`,
    ],
    ["a bare uuid", `/asset/${UUID}`],
    ["an album id", `/asset/${encodeURIComponent(album(1).id)}`],
    ["an extra segment", `/asset/${encodeURIComponent(ASSET)}/more`],
    [
      "an encoded slash",
      `/asset/stube%3Aphotos%3Aasset%3A${UUID.replace("-", "%2F")}`,
    ],
    ["a malformed escape", `/asset/%E0%A4%A`],
    ["no id", "/asset"],
  ])("asset_route_with_%s_sends_no_request", async (_name, path) => {
    const app = open(path);

    expect(
      await screen.findByText("This photo isn't available"),
    ).not.toBeNull();

    expect(reads(app, "/api/photos/v1/assets/")).toEqual([]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("asset_route_for_another_household_looks_like_a_missing_one", async () => {
    // The API answers a foreign household's id exactly as it answers an unknown one.
    const foreign = `stube:photos:asset:00000000-0000-7000-8000-0000000000ff`;
    open(`/asset/${encodeURIComponent(foreign)}`, {
      other: (url) =>
        url.pathname.endsWith("00000000-0000-7000-8000-0000000000ff")
          ? problem("Not found", 404, "urn:stube:problem:not-found")
          : undefined,
    });

    expect(
      await screen.findByText("This photo isn't available"),
    ).not.toBeNull();
  });
});

describe("The canonical album route", () => {
  const A = album(1).id;
  const found = () => json(detailOf(1));

  it("canonical_album_route_opens_the_album", async () => {
    const app = open(`/album/${encodeURIComponent(A)}`, { detail: found });

    expect(
      await screen.findByRole("heading", { level: 1, name: "Album 1" }),
    ).not.toBeNull();

    expect(app.detailRequests()).toHaveLength(1);
  });

  it("old_album_route_still_opens_the_album", async () => {
    open(`/albums/${encodeURIComponent(A)}`, { detail: found });

    expect(
      await screen.findByRole("heading", { level: 1, name: "Album 1" }),
    ).not.toBeNull();
  });

  it("canonical_album_route_not_available_for_an_invisible_album", async () => {
    open(`/album/${encodeURIComponent(A)}`, {
      detail: () => problem("Not found", 404, "urn:stube:problem:not-found"),
    });

    expect(
      await screen.findByText("This album isn't available"),
    ).not.toBeNull();
  });

  it.each([
    [
      "an asset id",
      `/album/${encodeURIComponent(`stube:photos:asset:${UUID}`)}`,
    ],
    ["a bare uuid", `/album/${UUID}`],
    ["an extra segment", `/album/${encodeURIComponent(A)}/x`],
  ])("album_route_with_%s_sends_no_request", async (_name, path) => {
    const app = open(path);

    expect(
      await screen.findByText("This album isn't available"),
    ).not.toBeNull();

    expect(app.detailRequests()).toEqual([]);
  });
});
