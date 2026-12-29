/**
 * PDFs, read by PDF.js in a worker of their own (files-open-known-types design D8). Its scripting
 * part is not in the bundle, and neither forms, attachments nor actions of a file are ever asked for.
 */
import {
  AnnotationMode,
  GlobalWorkerOptions,
  OPS,
  type PDFPageProxy,
  PDFWorker,
  PasswordException,
  TextLayer,
  getDocument,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import { addressOf } from "./address.ts";

export type PdfTrouble = "protected" | "broken" | "slow" | "long";
export class PdfError extends Error {
  readonly trouble: PdfTrouble;
  constructor(trouble: PdfTrouble) {
    super(trouble);
    this.trouble = trouble;
  }
}

/** Seconds a file may take to open, or a page to appear, before it is given up. */
const LONGEST = 20;
/** More pages than this make a page of the browser taller than browsers lay out. */
const MOST_PAGES = 5000;
/** A picture on a page with more pixels is left out; an A3 scan at 600 dpi has 70 million. */
const MOST_PIXELS = 100_000_000;
/** Pictures are made smaller than this in the worker, before they reach the page. */
const PICTURE_BYTES = 64 * 1024 * 1024;
/** Text beyond this many pieces on one page would hold up the window. */
const MOST_TEXT = 10_000;
const MOST_LINKS = 500;
const MOST_SIDE = 8192;
/**
 * Numbers in the lines and shapes drawn in one go. A worker told to end finishes that first: 600,000
 * take it some seconds. The window, which draws where no worker can, stands still meanwhile.
 */
const MOST_DRAWING = { worker: 600_000, window: 100_000 };
/**
 * Numbers in one filled shape or clip, three for each straight piece. With twice as many WebKit
 * takes 15 seconds to fill a shape and leaves the paper empty without an error. Lines are fine.
 */
const MOST_FILLED = 150_000;
/** Steps of one page. A step takes about 350 bytes, and a tab of a phone has little more than 1 GB. */
const MOST_STEPS = 1_000_000;
/** PDF.js lets the window work only after this many steps. */
const STEPS = 10;

export interface Paper {
  readonly pages: number;
  /** The first page's height for a width of one. */
  readonly ratio: number;
  page(number: number): Promise<PDFPageProxy>;
}

/** Rejects once `work` took too long. Time in a hidden tab, which draws nothing, does not count. */
function within<T>(work: Promise<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    let seconds = 0;
    const timer = setInterval(() => {
      if (!document.hidden && ++seconds >= LONGEST) reject(new PdfError("slow"));
    }, 1000);
    work.then(resolve, reject).finally(() => {
      clearInterval(timer);
    });
  });
}

/**
 * Character maps for Chinese, Japanese and Korean text whose font leaves them out. The bundle has no
 * room for all 168: rare and UTF-8 or UTF-32 ones are missing, and text that needs them stays empty.
 */
const compressed = import.meta.glob<string>(
  [
    "../node_modules/pdfjs-dist/cmaps/{Adobe-*-UCS2,Uni{JIS,GB,CNS,KS}-UTF16-*,Uni{JIS,GB}-UCS2-*}.bcmap",
    "../node_modules/pdfjs-dist/cmaps/{H,V,EUC-*,90ms*,GB-EUC-*,GBK{,p}-EUC-*,ETen*,B5pc-*,KSC-EUC-*,KSCms-*}.bcmap",
    "../node_modules/pdfjs-dist/wasm/{jbig2,openjpeg}.wasm",
    "../node_modules/pdfjs-dist/standard_fonts/Foxit{Symbol,Dingbats}.pfb",
  ],
  { query: "?url&inline", import: "default" },
);

/** The few files PDF.js asks for by name, out of the bundle; a name a PDF made up finds nothing. */
class BundledData {
  async fetch({ filename }: { filename: string }): Promise<Uint8Array> {
    const load = Object.entries(compressed).find(([path]) => path.endsWith(`/${filename}`))?.[1];
    if (!load) throw new Error(`${filename} is not in the bundle`);
    const packed = Uint8Array.from(atob((await load()).split(",")[1] ?? ""), (c) => c.charCodeAt(0));
    const stream = new Blob([packed]).stream().pipeThrough(new DecompressionStream("gzip"));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }
}

/** Opens `bytes`, which it takes over. Aborting `signal` ends the worker, whatever it is doing. */
export async function openPdf(bytes: ArrayBuffer, signal: AbortSignal): Promise<Paper> {
  const worker = new Worker(new URL("./pdf.worker.ts", import.meta.url), { type: "module" });
  const failed = new Promise<never>((_, reject) => {
    worker.onerror = () => {
      reject(new PdfError("broken"));
    };
  });
  failed.catch(() => undefined);
  // One shape of many pieces can take seconds, and no step within it can be interrupted. Drawn in
  // a worker it holds up nothing, and ends with it. PDF.js takes the port when it opens the file.
  const drawing =
    typeof OffscreenCanvas === "undefined"
      ? undefined
      : new Worker(new URL("./pdf.drawing.ts", import.meta.url), { type: "module" });
  GlobalWorkerOptions.rendererPorts = drawing ? [drawing] : [];
  const task = getDocument({
    data: new Uint8Array(bytes),
    worker: new PDFWorker({ port: worker as never }),
    BinaryDataFactory: BundledData,
    useWorkerFetch: false,
    cMapUrl: "maps/",
    standardFontDataUrl: "fonts/",
    wasmUrl: "wasm/",
    enableXfa: false,
    maxImageSize: MOST_PIXELS,
    canvasMaxAreaInBytes: PICTURE_BYTES,
    verbosity: 0,
  });
  const close = (): void => {
    // Asked first, so it frees its fonts; a busy worker does not answer.
    const end = (): void => {
      worker.terminate();
      drawing?.terminate();
    };
    const timer = setTimeout(end, 500);
    void task.destroy().then(() => {
      clearTimeout(timer);
      end();
    }, end);
  };
  signal.addEventListener("abort", close, { once: true });
  try {
    const file = await within(Promise.race([task.promise, failed]));
    if (file.numPages > MOST_PAGES) throw new PdfError("long");
    const { width, height } = (await within(file.getPage(1))).getViewport({ scale: 1 });
    return {
      pages: file.numPages,
      ratio: height / width,
      page: (number) => within(file.getPage(number)),
    };
  } catch (error) {
    signal.removeEventListener("abort", close);
    close();
    if (error instanceof PdfError) throw error;
    throw new PdfError(error instanceof PasswordException ? "protected" : "broken");
  }
}

/** Refuses a page whose lines and shapes would keep a worker, or the window, busy for too long. */
function bounded(
  inWorker: () => boolean,
): (step: number, list: { fnArray: number[]; argsArray: unknown[] }) => boolean {
  const costs: number[] = Array<number>(STEPS).fill(0);
  return (step, { fnArray, argsArray }) => {
    if (step >= MOST_STEPS) throw new Error("Too many steps");
    const [paint, [path]] =
      fnArray[step] === OPS.constructPath ? (argsArray[step] as [number, [ArrayLike<number> | null]]) : [0, [null]];
    const cost = path?.length ?? 0;
    if (cost > MOST_FILLED && paint !== OPS.stroke && paint !== OPS.closeStroke) throw new Error("Too large a shape");
    costs[step % STEPS] = cost;
    if (costs.reduce((sum, one) => sum + one, 0) > MOST_DRAWING[inWorker() ? "worker" : "window"])
      throw new Error("Too much to draw");
    return true;
  };
}

/** Draws `page` as wide as `width` on a new canvas of at most `room` pixels. */
export async function drawPage(
  page: PDFPageProxy,
  width: number,
  room: number,
  signal: AbortSignal,
): Promise<HTMLCanvasElement> {
  const size = page.getViewport({ scale: 1 });
  const height = (width * size.height) / size.width;
  const sharp = Math.min(
    window.devicePixelRatio || 1,
    Math.sqrt(room / (width * height)),
    MOST_SIDE / Math.max(width, height),
  );
  const viewport = page.getViewport({ scale: (width * sharp) / size.width });
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.floor(viewport.width));
  canvas.height = Math.max(1, Math.floor(viewport.height));
  const task = page.render({
    canvas,
    viewport,
    annotationMode: AnnotationMode.ENABLE,
    operationsFilter: bounded(() => task.isWorkerRendering),
  });
  const cancel = (): void => {
    task.cancel();
  };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    await within(task.promise);
    return canvas;
  } catch (error) {
    freeCanvas(canvas);
    throw error;
  } finally {
    signal.removeEventListener("abort", cancel);
  }
}

/** Safari keeps a canvas's memory until it has no size. */
export function freeCanvas(canvas: HTMLCanvasElement): void {
  canvas.width = canvas.height = 0;
}

/** Puts the words of `page` over its picture, to select and to be read out; false when it has none. */
export async function layText(
  page: PDFPageProxy,
  container: HTMLElement,
  signal: AbortSignal,
): Promise<boolean> {
  const reader = (page.streamTextContent() as ReadableStream<{ items: unknown[] }>).getReader();
  let pieces = 0;
  const layer = new TextLayer({
    textContentSource: new ReadableStream({
      async pull(controller) {
        const { value, done } = await reader.read();
        // PDF.js lays out all that is ready in one go; the window has its turn in between.
        await new Promise((turn) => setTimeout(turn));
        if (value) {
          pieces += value.items.length;
          controller.enqueue(value);
        }
        if (done) controller.close();
        else if (pieces >= MOST_TEXT) {
          controller.close();
          await reader.cancel(new Error("enough")).catch(() => undefined);
        }
      },
    }),
    container,
    viewport: page.getViewport({ scale: 1 }),
  });
  const cancel = (): void => {
    layer.cancel();
    reader.cancel(new Error("left")).catch(() => undefined);
  };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    await within(layer.render()).catch((error: unknown) => {
      // The picture is there; words that come too slowly are no reason to take it away.
      if (!(error instanceof PdfError)) throw error;
      cancel();
    });
    return container.textContent.trim() !== "";
  } finally {
    signal.removeEventListener("abort", cancel);
  }
}

export interface PdfLink {
  readonly href: string;
  readonly says: string;
  /** Percent of the page. */
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

/** The links of `page` that lead to the web, a mail address or a number; every other action is left out. */
export async function linksOf(page: PDFPageProxy): Promise<PdfLink[]> {
  const view = page.getViewport({ scale: 1 });
  const links: PdfLink[] = [];
  for (const note of (await within(page.getAnnotations())) as { subtype: string; url?: string; rect: number[] }[]) {
    if (note.subtype !== "Link" || !note.url || links.length >= MOST_LINKS) continue;
    const to = addressOf(note.url);
    if (typeof to === "string") continue;
    const [left = 0, bottom = 0, right = 0, top = 0] = note.rect;
    const [x1 = 0, y1 = 0] = view.convertToViewportPoint(left, bottom) as number[];
    const [x2 = 0, y2 = 0] = view.convertToViewportPoint(right, top) as number[];
    links.push({
      ...to,
      left: (Math.min(x1, x2) / view.width) * 100,
      top: (Math.min(y1, y2) / view.height) * 100,
      width: (Math.abs(x2 - x1) / view.width) * 100,
      height: (Math.abs(y2 - y1) / view.height) * 100,
    });
  }
  return links;
}
