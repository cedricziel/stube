import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const uuid = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(1000, 800);
});

const json = (body: unknown, etag = '"x"') =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

const SIZE = [1600, 1200] as const;
/** The places of the two faces, one in the middle and one in the lower right corner. */
const BOXES = [
  { x: 0.4, y: 0.3, width: 0.2, height: 0.25 },
  { x: 0.9, y: 0.88, width: 0.08, height: 0.1 },
];

/** A photo that is red where its faces are, and grey elsewhere. */
function picture(): string {
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = SIZE;
  const paint = canvas.getContext("2d");
  if (!paint) throw new Error("no canvas");
  paint.fillStyle = "#788";
  paint.fillRect(0, 0, ...SIZE);
  paint.fillStyle = "#c33";
  for (const { x, y, width, height } of BOXES)
    paint.fillRect(x * SIZE[0], y * SIZE[1], width * SIZE[0], height * SIZE[1]);
  return canvas.toDataURL("image/png");
}

async function openPhoto(motion = false) {
  const shown = picture();
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = () => shown;
  const items = [1, 2].map((n) => ({
    id: `stube:photos:asset:${uuid(n)}`,
    taken_local: `2026-07-12T10:00:0${String(n)}`,
    w: SIZE[0],
    h: SIZE[1],
    kind: "photo",
    has_motion: motion,
    favourite: false,
    thumbhash: null,
    thumb_v: "v1",
  }));
  ctx.api.fetch = (path, init) => {
    const { pathname } = new URL(path, location.origin);
    if (pathname.endsWith("/status"))
      return Promise.resolve(
        json({
          intelligence: {
            semantic: { enabled: false, reading: false },
            faces: { enabled: true },
          },
        }),
      );
    if (pathname.endsWith("/faces"))
      return Promise.resolve(
        json({
          items: BOXES.map((box, n) => ({
            id: `stube:photos:face:${uuid(n + 10)}`,
            box,
            person:
              n === 0
                ? { id: `stube:photos:person:${uuid(1)}`, name: "Anna" }
                : null,
          })),
        }),
      );
    if (init?.method === "PUT")
      return Promise.resolve(
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:forbidden",
            title: "Forbidden",
            status: 403,
          }),
          {
            status: 403,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );
    if (pathname.endsWith("/persons"))
      return Promise.resolve(
        json({
          items: path.includes("Ben")
            ? [
                {
                  id: `stube:photos:person:${uuid(3)}`,
                  name: "Ben",
                  hidden: false,
                  revision: 1,
                  cover: {
                    face: `stube:photos:face:${uuid(30)}`,
                    asset: items[0]?.id,
                    box: BOXES[0],
                  },
                },
              ]
            : [],
          next_cursor: null,
        }),
      );
    return Promise.resolve(
      pathname === "/api/photos/v1/timeline/buckets"
        ? json({ buckets: [{ key: "2026-07", count: 2, etag: '"b"' }] })
        : pathname.startsWith("/api/photos/v1/timeline/")
          ? json({ items })
          : new Response(null, { status: 404 }),
    );
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  const listbox = await screen.findByRole("listbox", {
    name: "Photo timeline",
  });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(2);
  });
  listbox.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  const dialog = await screen.findByRole("dialog");
  await waitFor(() => {
    expect(dialog.querySelectorAll("[data-face]")).toHaveLength(2);
  });
  return dialog;
}
const frames = (dialog: HTMLElement) => [
  ...dialog.querySelectorAll<HTMLElement>("[data-face]"),
];

/** Where the photo itself is drawn; `contain` leaves room beside or above it. */
function drawn(dialog: HTMLElement): DOMRect {
  const image = [...dialog.querySelectorAll("img")].find(
    (one) => one.classList.contains("preview") || !one.hidden,
  );
  if (!image) throw new Error("no photo");
  const box = image.getBoundingClientRect();
  const scale = Math.min(box.width / SIZE[0], box.height / SIZE[1]);
  const [width, height] = [SIZE[0] * scale, SIZE[1] * scale];
  return new DOMRect(
    box.x + (box.width - width) / 2,
    box.y + (box.height - height) / 2,
    width,
    height,
  );
}
function expectOnFaces(dialog: HTMLElement): void {
  const photo = drawn(dialog);
  expect(photo.width).toBeGreaterThan(50);
  expect(frames(dialog)).toHaveLength(BOXES.length);
  frames(dialog).forEach((frame, n) => {
    const box = BOXES[n];
    if (!box) throw new Error("no box");
    const at = frame.getBoundingClientRect();
    expect(at.x).toBeCloseTo(photo.x + box.x * photo.width, -0.3);
    expect(at.y).toBeCloseTo(photo.y + box.y * photo.height, -0.3);
    expect(at.width).toBeCloseTo(box.width * photo.width, -0.3);
    expect(at.height).toBeCloseTo(box.height * photo.height, -0.3);
  });
}

/** What has the focus, also inside the window of the app. */
function focused(): Element | null {
  let at = document.activeElement;
  while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
  return at;
}

/** The names of the buttons in the viewer's row, which must be one row. */
function row(dialog: HTMLElement): (string | null)[] {
  const buttons = [
    ...dialog.querySelectorAll<HTMLElement>(
      ".viewer-actions button:not([role='menuitem'])",
    ),
  ];
  const tops = buttons.map((one) =>
    Math.round(one.getBoundingClientRect().top),
  );
  expect(new Set(tops).size).toBe(1);
  return buttons.map((one) => one.getAttribute("aria-label"));
}

describe("The faces button on a phone", () => {
  it.each([320, 390])("takes_the_place_of_info_at_%i", async (width) => {
    await page.viewport(width, 700);
    const dialog = await openPhoto();
    await waitFor(() => {
      expect(row(dialog)).toEqual([
        "Show faces",
        "Favourite",
        "More",
        "Previous photo",
        "Next photo",
      ]);
    });
    await userEvent.click(screen.getByRole("button", { name: "More" }));
    screen.getByRole("menuitem", { name: "Info" });
  });

  it("goes_behind_more_with_a_live_photo_and_says_what_it_does", async () => {
    await page.viewport(320, 700);
    const dialog = await openPhoto(true);
    await waitFor(() => {
      expect(row(dialog)).toEqual([
        "Play Live Photo",
        "Favourite",
        "More",
        "Previous photo",
        "Next photo",
      ]);
    });
    const choose = async (name: string) => {
      await userEvent.click(screen.getByRole("button", { name: "More" }));
      await userEvent.click(screen.getByRole("menuitem", { name }));
    };
    const [anna] = frames(dialog);
    if (!anna) throw new Error("no frame");
    await choose("Show faces");
    await waitFor(() => {
      expect(getComputedStyle(anna).opacity).toBe("1");
    });
    await choose("Hide faces");
    await waitFor(() => {
      expect(getComputedStyle(anna).opacity).toBe("0");
    });
  });
});

describe("Frames in the viewer", () => {
  it("the_question_keeps_the_keyboard", async () => {
    await page.viewport(1000, 800);
    const dialog = await openPhoto();
    await userEvent.click(screen.getByRole("button", { name: "Show faces" }));
    const [anna, nobody] = frames(dialog);
    nobody?.focus();
    await userEvent.keyboard("{Enter}");
    const asked = await screen.findByRole("dialog", { name: "Who is this?" });
    const field = () => asked.querySelector("input");
    await waitFor(() => {
      expect(focused()).toBe(field());
    });
    await userEvent.keyboard("Ben{Enter}");
    await screen.findByText(/already somebody called Ben/);
    expect(focused()).toBe(field());
    await userEvent.keyboard("{Enter}");
    await screen.findByText(/You can't change people/);
    await waitFor(() => {
      expect(asked.contains(focused())).toBe(true);
    });
    await userEvent.keyboard("{Escape}");
    anna?.focus();
    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Anna" });
    await waitFor(() => {
      expect(focused()?.textContent).toContain("Somebody else");
    });
  });

  it("stay_on_the_faces_in_a_wide_and_a_tall_window_and_beside_the_details", async () => {
    await page.viewport(1200, 500);
    const dialog = await openPhoto();
    expectOnFaces(dialog);
    await page.viewport(390, 844);
    await waitFor(() => {
      expectOnFaces(dialog);
    });
    await userEvent.click(await screen.findByRole("button", { name: "More" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Info" }));
    await waitFor(() => {
      expectOnFaces(dialog);
    });
  });

  it("stay_on_the_faces_at_actual_size_and_while_it_is_moved", async () => {
    await page.viewport(1000, 800);
    const dialog = await openPhoto();
    await userEvent.click(screen.getByRole("button", { name: "Zoom" }));
    const region = await waitFor(() => {
      const found = dialog.querySelector<HTMLElement>(".canvas.actual");
      if (!found) throw new Error("not zoomed");
      return found;
    });
    expectOnFaces(dialog);
    const before = frames(dialog)[0]?.getBoundingClientRect().x ?? 0;
    region.scrollTo(200, 100);
    await waitFor(() => {
      expect(frames(dialog)[0]?.getBoundingClientRect().x).toBeCloseTo(
        before - 200,
        0,
      );
    });
    expectOnFaces(dialog);
  });

  it("show_under_the_mouse_and_all_together_on_request", async () => {
    await page.viewport(1000, 800);
    const dialog = await openPhoto();
    const [anna, nobody] = frames(dialog);
    if (!anna || !nobody) throw new Error("no frames");
    const seen = (frame: HTMLElement) => getComputedStyle(frame).opacity;
    expect([seen(anna), seen(nobody)]).toEqual(["0", "0"]);

    await userEvent.hover(anna);
    expect([seen(anna), seen(nobody)]).toEqual(["1", "0"]);
    await userEvent.click(screen.getByRole("button", { name: "Show faces" }));
    expect([seen(anna), seen(nobody)]).toEqual(["1", "1"]);

    // The name of a face in the corner stays inside the picture's area.
    const stage = dialog.querySelector(".stage")?.getBoundingClientRect();
    const name = nobody.querySelector(".name")?.getBoundingClientRect();
    expect(name?.right).toBeLessThanOrEqual(stage?.right ?? 0);
    expect(name?.bottom).toBeLessThanOrEqual(stage?.bottom ?? 0);
  });

  it("a_finger_that_taps_a_face_opens_it_and_one_that_swipes_moves_on", async () => {
    await page.viewport(390, 844);
    const dialog = await openPhoto();
    const [anna] = frames(dialog);
    if (!anna) throw new Error("no frame");
    // Also where a mouse is there too, as on a laptop with a touchscreen.
    anna.dispatchEvent(
      new PointerEvent("click", { bubbles: true, pointerType: "touch" }),
    );
    await new Promise((done) => setTimeout(done, 200));
    expect(screen.queryByRole("dialog", { name: "Anna" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Show faces" }));
    const at = anna.getBoundingClientRect();
    const finger = (type: string, x: number) =>
      anna.dispatchEvent(
        new PointerEvent(type, {
          bubbles: true,
          pointerId: 5,
          pointerType: "touch",
          isPrimary: true,
          clientX: x,
          clientY: at.y + 5,
        }),
      );
    finger("pointerdown", at.x + 5);
    expect(dialog.querySelector(".stage")?.hasPointerCapture(5)).toBe(false);
    finger("pointerup", at.x + 5);
    expect(dialog.textContent).toContain("1 of 2 loaded");
    finger("pointerdown", at.x + 5);
    finger("pointerup", at.x - 100);
    await waitFor(() => {
      expect(dialog.textContent).toContain("2 of 2 loaded");
    });
    await waitFor(() => {
      expect(frames(dialog)).toHaveLength(2);
    });

    await userEvent.click(frames(dialog)[0] ?? dialog);
    const asked = await screen.findByRole("dialog", { name: "Anna" });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect((asked as HTMLDialogElement).open).toBe(false);
    });
    expect((dialog as HTMLDialogElement).open).toBe(true);
  });
});
