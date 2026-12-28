import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import { SPACES, fileId, filesContext, node, nodePath } from "./fixtures.ts";

const PAPER = node(fileId(61), "invitation.pdf", {
  media_type: "application/pdf",
});
const content = `GET /api/files/v1/files/${pathId(PAPER.id)}/content?disposition=inline`;

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
  Reflect.deleteProperty(navigator, "pdfViewerEnabled");
});

/** Opens `file` in a browser that does or does not show PDFs itself. */
function open(file: typeof PAPER, { viewer = true, served = "" } = {}) {
  Object.defineProperty(navigator, "pdfViewerEnabled", {
    configurable: true,
    value: viewer,
  });
  const made: string[] = [];
  vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
    made.push((blob as Blob).type);
    return "blob:paper";
  });
  const revoked = vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${file.id}`,
    api: {
      ...SPACES,
      [nodePath(file.id)]: file,
      [content]: () =>
        new Response("<script>1</script>", {
          headers: { "content-type": served || "application/pdf" },
        }),
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx, made, revoked };
}

const says = (el: HTMLElement, words: string) =>
  waitFor(() => {
    expect(el.textContent).toContain(words);
  });

describe("PDF preview", () => {
  it("frames a blob it typed itself, whatever the server calls the bytes", async () => {
    const { el, made } = open(PAPER, { served: "text/html" });
    await waitFor(() => {
      expect(el.querySelector("iframe")?.getAttribute("src")).toBe(
        "blob:paper",
      );
    });
    expect(made).toEqual(["application/pdf"]);
  });

  it.each(["text/html", "image/svg+xml", "application/xhtml+xml"])(
    "never frames %s",
    async (type) => {
      const file = node(PAPER.id, "page", { media_type: type });
      const { el } = open(file);
      await says(el, "Download it to open it.");
      expect(el.querySelector("iframe")).toBeNull();
    },
  );

  it("offers the download where the browser shows no PDF", async () => {
    const { el, ctx } = open(PAPER, { viewer: false });
    await says(el, "Download it to open it.");
    expect(el.querySelector("iframe")).toBeNull();
    expect(ctx.calls.api).not.toContain(content);
  });

  /** A host page may allow no frames: the Stube app's webview keeps `frame-src 'none'`. */
  it("offers the download where the page refuses the frame", async () => {
    const { el, revoked } = open(PAPER);
    await waitFor(() => {
      expect(el.querySelector("iframe")).not.toBeNull();
    });
    document.dispatchEvent(
      Object.assign(new Event("securitypolicyviolation"), {
        violatedDirective: "frame-src",
        blockedURI: "blob",
      }),
    );
    await says(el, "Download it to open it.");
    expect(el.querySelector("iframe")).toBeNull();
    // Nothing shows the bytes any more, so they are not kept.
    expect(revoked).toHaveBeenCalledWith("blob:paper");
  });
});
