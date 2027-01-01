import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const assetId = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
// Large enough to be zoomed, so the viewer's zoom keys are live.
const items = [1, 2, 3].map((n) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 6000,
  h: 4000,
  kind: "photo",
  has_motion: false,
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
}));

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", etag: '"e"' },
  });

/** The viewer on the second of three photos, with its "Share link" dialog open. */
async function openShare() {
  const canvas = document.createElement("canvas");
  canvas.width = 1600;
  canvas.height = 1200;
  const picture = canvas.toDataURL("image/png");
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = () => picture;
  ctx.api.fetch = (path, init) => {
    const { pathname } = new URL(path, location.origin);
    if (pathname === "/api/v1/authz/check")
      return Promise.resolve(json({ allowed: true }));
    if (pathname === `/api/photos/v1/assets/${assetId(2)}`)
      return Promise.resolve(json({ state: "ready" }));
    if (pathname === "/api/v1/share-links")
      return Promise.resolve(
        init?.method === "POST"
          ? json(
              {
                id: "stube:core:link:00000000-0000-7000-8000-000000000001",
                url: "https://stube.example/s/#t",
              },
              201,
            )
          : json({ items: [], next_cursor: null }),
      );
    return Promise.resolve(
      json(
        pathname === "/api/photos/v1/timeline/buckets"
          ? { buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] }
          : { items },
      ),
    );
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  const listbox = await screen.findByRole("listbox", {
    name: "Photo timeline",
  });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(3);
  });
  listbox.focus();
  await userEvent.keyboard("{ArrowRight}{ArrowRight}{Enter}");
  const viewer = await screen.findByRole("dialog");
  expect(viewer.textContent).toContain("2 of 3 loaded");
  const offer = await within(viewer).findByRole("button", {
    name: "Share link",
  });
  await userEvent.click(offer);
  const dialog = await screen.findByRole("dialog", { name: "Share link" });
  const password = await within(dialog).findByLabelText<HTMLInputElement>(
    "Password (optional)",
  );
  return { viewer, offer, dialog, password };
}

describe("Share link over the viewer in a real browser", () => {
  it("leaves_the_keys_to_the_fields_of_the_dialog", async () => {
    const { viewer, dialog, password } = await openShare();

    await userEvent.click(password);
    await userEvent.keyboard("a-b+c=d{ArrowLeft}{ArrowRight}");

    expect(password.value).toBe("a-b+c=d");
    expect(dialog.isConnected).toBe(true);
    expect(viewer.textContent).toContain("2 of 3 loaded");

    await userEvent.keyboard("efghij");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Create link" }),
    );
    const link = await within(dialog).findByLabelText<HTMLInputElement>("Link");
    await userEvent.click(link);
    await userEvent.keyboard("{ArrowRight}{ArrowLeft}");

    expect(link.isConnected).toBe(true);
    expect(link.value).toBe("https://stube.example/s/#t");
    expect(viewer.textContent).toContain("2 of 3 loaded");
  });

  it.each(["Close", "Escape"])(
    "closes_with_%s_back_to_share_link",
    async (how) => {
      const { viewer, offer, dialog } = await openShare();

      if (how === "Close")
        await userEvent.click(
          within(dialog).getByRole("button", { name: "Close" }),
        );
      else await userEvent.keyboard("{Escape}");

      await waitFor(() => {
        expect(screen.queryByRole("dialog", { name: "Share link" })).toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(offer);
      });
      expect(viewer.isConnected).toBe(true);
      expect(viewer.textContent).toContain("2 of 3 loaded");
    },
  );
});
