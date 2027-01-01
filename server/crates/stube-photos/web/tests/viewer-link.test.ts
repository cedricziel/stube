import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  asset,
  detailOf,
  json,
  open,
  pageOf,
  photo,
} from "./albums-helpers.ts";
import { A, day, label, settle, viewer } from "./album-remove-helpers.ts";

beforeAll(polyfillDialog);

const NOTE =
  "People with the link see and can download a smaller copy, without location or camera data.";
const MOTION = "The motion is not included.";

function server(
  options: {
    may?: boolean;
    extra?: Record<string, unknown>;
    role?: string;
    state?: string;
  } = {},
) {
  const checks: unknown[] = [];
  const made: unknown[] = [];
  open(albumPath(A), {
    ...(options.role ? { session: { kind: "user", role: options.role } } : {}),
    detail: () => json(detailOf(1)),
    assets: () => pageOf([{ ...day(1), ...options.extra }]),
    other: (url, init) => {
      const body =
        typeof init?.body === "string"
          ? (JSON.parse(init.body) as unknown)
          : null;
      if (url.pathname === "/api/v1/authz/check") {
        checks.push(body);
        return json({ allowed: options.may ?? true });
      }
      if (
        url.pathname ===
        `/api/photos/v1/assets/${asset(1).split(":").pop() ?? ""}`
      )
        return json({ state: options.state ?? "ready" });
      if (url.pathname !== "/api/v1/share-links") return undefined;
      if (init?.method !== "POST")
        return json({ items: [], next_cursor: null });
      made.push(body);
      return json(
        {
          id: "stube:core:link:00000000-0000-7000-8000-000000000001",
          url: "https://stube.example/s/#t",
        },
        { status: 201 },
      );
    },
  });
  return { checks, made };
}

const offer = (view: HTMLElement) =>
  within(view).queryByRole("button", { name: "Share link" });

async function dialogFor(view: HTMLElement) {
  await fireEvent.click(
    await within(view).findByRole("button", { name: "Share link" }),
  );
  return screen.findByRole("dialog", { name: "Share link" });
}

describe("Share link from the viewer", () => {
  it("says_what_the_link_gives_before_it_is_made_and_makes_it", async () => {
    const { checks, made } = server();
    const dialog = await dialogFor(await viewer(1, label(1)));

    expect(checks).toContainEqual({ permission: "share", object: asset(1) });
    expect(await within(dialog).findByText(NOTE)).not.toBeNull();
    expect(within(dialog).queryByText(MOTION)).toBeNull();
    expect(made).toEqual([]);
    await within(dialog).findByLabelText("Password (optional)");
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Create link" }),
    );
    await within(dialog).findByLabelText("Link");
    expect(made).toMatchObject([{ object: asset(1), role: "viewer" }]);
  });

  it.each([
    ["pending", "A link can be made once the preview of this photo is ready."],
    ["failed", "This photo can't be shown, so it can't be shared by link."],
  ])("offers_no_link_while_the_preview_is_%s", async (state, why) => {
    const { made } = server({ state });
    const dialog = await dialogFor(await viewer(1, label(1)));

    await within(dialog).findByText(why);
    expect(
      within(dialog).queryByRole("button", { name: "Create link" }),
    ).toBeNull();
    expect(made).toEqual([]);
  });

  it("says_that_a_live_photo_link_leaves_the_motion_out", async () => {
    server({
      extra: photo(1, { has_motion: true, taken_local: day(1).taken_local }),
    });
    const dialog = await dialogFor(await viewer(1, label(1)));

    expect(await within(dialog).findByText(MOTION)).not.toBeNull();
  });

  it("is_not_offered_to_someone_who_may_not_share_the_photo", async () => {
    const { checks } = server({ may: false });
    const view = await viewer(1, label(1));
    await waitFor(() => {
      expect(checks.length).toBeGreaterThan(0);
    });
    await settle();

    expect(offer(view)).toBeNull();
  });

  it("is_not_offered_for_a_video", async () => {
    const { checks } = server({ extra: { kind: "video" } });
    const view = await viewer(1, label(1).replace("Photo", "Video"));
    await settle();

    expect(offer(view)).toBeNull();
    expect(checks).toEqual([]);
  });

  it("is_not_offered_to_a_guest", async () => {
    const { checks } = server({ role: "guest" });
    await settle();

    expect(checks).toEqual([]);
  });
});
