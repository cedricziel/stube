import { waitFor } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "@testing-library/svelte";
import { mount } from "./mount.ts";
import { type FileNode, pathId } from "../src/api.ts";
import { type Paper, PdfError, type PdfTrouble, openPdf } from "../src/pdf.ts";
import PdfView from "../src/PdfView.svelte";
import { texts } from "../src/texts/de.ts";
import { axeViolations } from "./axe.ts";
import { SPACES, fileId, filesContext, node, nodePath } from "./fixtures.ts";
import WithTexts from "./WithTexts.svelte";

/**
 * When Files draws a PDF and what it says when it cannot. The drawing needs a worker and a canvas,
 * so `files-pdf.test.ts` in `stube_module` checks it in a real browser.
 */
vi.mock(import("../src/pdf.ts"), async (original) => ({
  ...(await original()),
  openPdf: vi.fn(),
}));

const PAPER = node(fileId(61), "invitation.pdf", {
  media_type: "application/pdf",
});
const content = `GET /api/files/v1/files/${pathId(PAPER.id)}/content?disposition=inline`;

const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  // It never opens, which leaves the pages out of these tests.
  vi.mocked(openPdf).mockReturnValue(new Promise<Paper>(() => undefined));
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.mocked(openPdf).mockReset();
});

function open(
  file: FileNode,
  options: { answer?: Response; link?: boolean } = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${file.id}`,
    ...(options.link ? { session: { kind: "link" as const } } : {}),
    api: {
      ...SPACES,
      [nodePath(file.id)]: file,
      [content]: () =>
        options.answer ??
        new Response("%PDF-", { headers: { "content-type": "text/html" } }),
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx, handle };
}

const says = (el: HTMLElement, words: string) =>
  waitFor(() => {
    expect(el.textContent).toContain(words);
  });

describe("PDF preview", () => {
  it("reads_the_bytes_itself_whatever_the_server_calls_them", async () => {
    const { el } = open(PAPER);
    await waitFor(() => {
      expect(openPdf).toHaveBeenCalledOnce();
    });
    expect(vi.mocked(openPdf).mock.calls[0]?.[0].byteLength).toBe(5);
    expect(el.querySelector("iframe, embed, object")).toBeNull();
  });

  it("the_pages_and_their_controls_have_names", async () => {
    vi.mocked(openPdf).mockResolvedValue({
      pages: 3,
      ratio: 1.4,
      page: () => new Promise(() => undefined),
    });
    const { el } = open(PAPER);
    await says(el, "Page 1 of 3");
    const names = [...el.querySelectorAll("[role=toolbar] button")].map(
      (button) => button.getAttribute("aria-label"),
    );
    expect(names).toEqual([
      "Previous page",
      "Next page",
      "Zoom out",
      "Fit to width, now 100 percent",
      "Zoom in",
    ]);
    expect(
      el.querySelector("section[aria-busy=true]")?.getAttribute("aria-label"),
    ).toBe("Page 1 of 3");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("speaks_german_in_a_german_window", async () => {
    vi.mocked(openPdf).mockResolvedValue({
      pages: 3,
      ratio: 1.4,
      page: () => new Promise(() => undefined),
    });
    const inGerman = {
      texts,
      shows: PdfView,
      given: { bytes: new ArrayBuffer(5) },
    } as never;
    const { container, unmount } = render(WithTexts, inGerman);
    await says(container, "Seite 1 von 3");
    const names = [...container.querySelectorAll("[role=toolbar] button")].map(
      (button) => button.getAttribute("aria-label"),
    );
    expect(names).toEqual([
      "Vorherige Seite",
      "Nächste Seite",
      "Verkleinern",
      "An die Breite anpassen, jetzt 100 Prozent",
      "Vergrößern",
    ]);
    unmount();

    vi.mocked(openPdf).mockRejectedValue(new PdfError("protected"));
    await says(
      render(WithTexts, inGerman).container,
      "Diese PDF-Datei ist mit einem Passwort geschützt. Lade sie herunter, um sie zu öffnen.",
    );
  });

  it("leaving_stops_the_reader", async () => {
    const { handle } = open(PAPER);
    await waitFor(() => {
      expect(openPdf).toHaveBeenCalledOnce();
    });
    const signal = vi.mocked(openPdf).mock.calls[0]?.[1];
    expect(signal?.aborted).toBe(false);
    await handle.unmount();
    expect(signal?.aborted).toBe(true);
  });

  it.each<[PdfTrouble, string]>([
    [
      "protected",
      "This PDF is protected with a password. Download it to open it.",
    ],
    [
      "broken",
      "This PDF is damaged, or it is not a PDF. Download it to open it.",
    ],
    ["slow", "This PDF takes too long to show. Download it to open it."],
    [
      "long",
      "This PDF has too many pages to show here. Download it to open it.",
    ],
  ])("a_%s_pdf_says_so_and_offers_the_download", async (trouble, sentence) => {
    vi.mocked(openPdf).mockRejectedValue(new PdfError(trouble));
    const { el } = open(PAPER);
    await says(el, sentence);
    expect(el.querySelector("[role=alert]")?.textContent).toBe(sentence);
    expect(
      el.querySelector<HTMLButtonElement>("button.download")?.disabled,
    ).toBe(false);
  });

  it("a_large_pdf_is_not_read", async () => {
    const { el, ctx } = open({ ...PAPER, size: 64 * 1024 * 1024 + 1 });
    await says(
      el,
      "This PDF is too large to show here. Download it to open it.",
    );
    expect(ctx.calls.api).not.toContain(content);
  });

  it("without_access_nothing_is_shown", async () => {
    const { el } = open(PAPER, {
      answer: Response.json(
        {
          type: "urn:stube:problem:not-found",
          title: "Not found",
          status: 404,
        },
        {
          status: 404,
          headers: { "content-type": "application/problem+json" },
        },
      ),
    });
    await says(el, "Not found");
    expect(openPdf).not.toHaveBeenCalled();
    expect(el.textContent).not.toContain(PAPER.name);
  });

  it.each(["text/html", "image/svg+xml", "application/xhtml+xml"])(
    "never_reads_%s_as_a_pdf",
    async (type) => {
      const { el } = open(node(PAPER.id, "page", { media_type: type }));
      await says(el, "This file can't be shown here. Download it to open it.");
      expect(openPdf).not.toHaveBeenCalled();
    },
  );
});
