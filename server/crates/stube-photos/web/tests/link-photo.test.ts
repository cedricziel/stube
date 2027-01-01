import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";

const uuid = "0190aa00-0000-7000-8000-000000000001";
const id = `stube:photos:asset:${uuid}`;
const ASSET = `GET /api/photos/v1/assets/${uuid}`;
const PREVIEW = `GET /api/photos/v1/assets/${uuid}/thumbnail/preview`;
const ready = { id, kind: "photo", state: "ready", width: 1920, height: 1440 };
const GONE =
  "This photo is no longer shared. Ask the person who sent you the link for a new one.";
const picture = () =>
  new Response("bytes", { headers: { "content-type": "image/jpeg" } });

let stop: (() => void) | undefined;
let saved: { name: string; href: string }[] = [];

function open(api: Record<string, unknown>, locale = "en") {
  const ctx = createTestContext({
    module: { id: "photos", version: "0.0.0" },
    session: { kind: "link", locale },
    intent: { kind: "open", objects: [{ id, type: "photos/asset" }] },
    api,
  });
  const element = document.body.appendChild(document.createElement("div"));
  const handle = mount(element, ctx);
  stop = () => {
    void handle.unmount();
    element.remove();
  };
  return ctx;
}

beforeEach(() => {
  saved = [];
  URL.createObjectURL = vi.fn(() => "blob:preview");
  URL.revokeObjectURL = vi.fn();
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    saved.push({ name: this.download, href: this.href });
  });
});

afterEach(() => {
  stop?.();
  stop = undefined;
  vi.restoreAllMocks();
});

describe("a shared photo", () => {
  it("shows the preview, asking for the photo and nothing else", async () => {
    const ctx = open({ [ASSET]: ready, [PREVIEW]: picture });

    const image = await screen.findByRole("img", { name: "Shared photo" });

    expect(image.getAttribute("src")).toBe("blob:preview");
    expect(ctx.calls.api).toEqual([ASSET, PREVIEW]);
    expect(ctx.calls.window).toEqual([["setTitle", "Shared photo"]]);
  });

  it("downloads the preview as photo.jpg without asking again", async () => {
    const ctx = open({ [ASSET]: ready, [PREVIEW]: picture });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Download" }),
    );

    expect(saved).toEqual([{ name: "photo.jpg", href: "blob:preview" }]);
    expect(ctx.calls.api).toEqual([ASSET, PREVIEW]);
  });

  it.each([
    ["en", "This is a smaller copy of the photo."],
    ["de", "Das ist eine kleinere Kopie des Fotos."],
  ])(
    "says in %s that the download is a smaller copy",
    async (locale, words) => {
      open({ [ASSET]: ready, [PREVIEW]: picture }, locale);

      const note = await screen.findByText(words);

      const button = screen.getByRole("button");
      expect(
        button.compareDocumentPosition(note) & Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
      expect(button.getAttribute("aria-describedby")).toBe(note.id);
    },
  );

  it("does not speak of a copy when there is none", async () => {
    open({ [ASSET]: { ...ready, state: "pending" } });

    await screen.findByText("This photo is not ready yet.");

    expect(screen.queryByText(/smaller copy/)).toBeNull();
  });

  it("says a photo is not ready and never asks for anything but the preview", async () => {
    const ctx = open({ [ASSET]: { ...ready, state: "pending" } });

    await screen.findByText("This photo is not ready yet.");

    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByRole("button", { name: "Download" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(ctx.calls.api).toEqual([ASSET, ASSET]);
    });
  });

  it("says a photo that is gone is no longer shared, and whom to ask", async () => {
    open({});

    await screen.findByText(GONE);

    expect(screen.queryByRole("button")).toBeNull();
  });

  it("says a photo that failed can't be shown, with nothing to try", async () => {
    const ctx = open({ [ASSET]: { ...ready, state: "failed" } });

    await screen.findByText(
      "This photo can't be shown. Ask the person who sent you the link to send the photo another way.",
    );

    expect(screen.queryByRole("button")).toBeNull();
    expect(ctx.calls.api).toEqual([ASSET]);
  });

  it.each([401, 403, 410])(
    "says no longer shared when the photo or its preview answers %i",
    async (status) => {
      const refused = () => new Response(null, { status });
      for (const api of [
        { [ASSET]: refused },
        { [ASSET]: ready, [PREVIEW]: refused },
      ]) {
        open(api);
        await screen.findByText(GONE);
        expect(screen.queryByRole("button")).toBeNull();
        stop?.();
      }
      stop = undefined;
    },
  );

  it("says these things in German", async () => {
    open({ [ASSET]: { ...ready, state: "failed" } }, "de-DE");

    await screen.findByText(
      "Dieses Foto kann nicht angezeigt werden. Bitte die Person, die dir den Link geschickt hat, dir das Foto anders zu schicken.",
    );
    stop?.();
    open({}, "de-DE");
    await screen.findByText(
      "Dieses Foto wird nicht mehr geteilt. Bitte die Person, die dir den Link geschickt hat, um einen neuen.",
    );
  });

  it("speaks German to a German browser", async () => {
    open({ [ASSET]: ready, [PREVIEW]: picture }, "de-DE");

    await screen.findByRole("img", { name: "Geteiltes Foto" });

    expect(screen.getByRole("button", { name: "Herunterladen" })).toBeTruthy();
  });
});
