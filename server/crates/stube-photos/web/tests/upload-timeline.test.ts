import { fireEvent, waitFor } from "@testing-library/svelte";
import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { uploads } from "../src/uploads.ts";
import { ROOT } from "./upload-fake.ts";
import { fakeServer, HASH } from "./upload-server.ts";

const mounted: (() => void)[] = [];

afterEach(async () => {
  uploads.cancelHeld();
  await uploads.idle();
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const photo = (name = "a.jpg"): File =>
  new File(["abc"], name, { type: "image/jpeg", lastModified: 0 });

function open(state: Parameters<typeof fakeServer>[0] = {}) {
  const server = fakeServer(state);
  server.answer.on = (call) =>
    call.route === "GET /api/photos/v1/timeline/buckets"
      ? Response.json({ buckets: [] })
      : null;
  const base = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  const context: ModuleContext = {
    ...base,
    // As the web shell has it today: no event ever arrives.
    events: { subscribe: () => () => undefined },
    api: {
      ...base.api,
      fetch: (path: string, init?: RequestInit) => server.api.fetch(path, init),
    },
  };
  const element = document.createElement("div");
  document.body.append(element);
  const handle = mount(element, context);
  let closed = false;
  const close = (): void => {
    if (!closed) void handle.unmount();
    closed = true;
  };
  mounted.push(close);
  return { server, element, base, close };
}

const button = (element: Element, name: string): HTMLButtonElement | null =>
  [...element.querySelectorAll("button")].find(
    (b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === name,
  ) ?? null;

const found = (element: Element, name: string): Promise<HTMLButtonElement> =>
  waitFor(() => {
    const at = button(element, name);
    if (!at) throw new Error(`no ${name} button`);
    return at;
  });

const choose = async (element: Element, files: File[]): Promise<void> => {
  const input = element.querySelector<HTMLInputElement>("input[type=file]");
  if (!input) throw new Error("no file input");
  await fireEvent.change(input, { target: { files } });
};

const drop = (element: Element, files: File[]): Promise<boolean> => {
  const main = element.querySelector("main");
  if (!main) throw new Error("no page");
  return fireEvent.drop(main, {
    dataTransfer: { files, types: ["Files"] },
  });
};

const FILES = "POST /api/files/v1/files";

const leaving = (): boolean => {
  const event = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented;
};

describe("Upload on the timeline", () => {
  it("button_uploads_chosen_files", async () => {
    const { server, element } = open();
    await found(element, "Upload");
    await choose(element, [photo("a.jpg"), photo("b.jpg")]);
    await uploads.idle();
    expect(server.routes(FILES)).toHaveLength(2);
    await waitFor(() => {
      expect(element.textContent).toContain("2 of 2 uploaded");
    });
  });

  it("timeline_is_read_only_once_the_asset_exists", async () => {
    const { server, element } = open();
    server.answer.indexes = false;
    const reads = (): number =>
      server.routes("GET /api/photos/v1/timeline/buckets").length;
    await found(element, "Upload");
    await choose(element, [photo()]);
    await uploads.idle();
    const before = reads();
    // Longer than the first looks: nothing has changed, so nothing is read.
    await new Promise((resolve) => setTimeout(resolve, 1500));
    expect(reads()).toBe(before);
    server.found[HASH] = "stube:photos:asset:new";
    await waitFor(
      () => {
        expect(reads()).toBe(before + 1);
      },
      { timeout: 4000 },
    );
  }, 10_000);

  it("landed_upload_keeps_scroll_and_selection", async () => {
    const { server, element } = open();
    const asset = (n: number, month: string) => ({
      id: `stube:photos:asset:00000000-0000-7000-8000-00000000000${String(n)}`,
      taken_local: `${month}-12T10:00:00`,
      w: 1200,
      h: 800,
      kind: "photo",
      favourite: false,
      archived: false,
      thumbhash: null,
      thumb_v: "v1",
    });
    let landed = false;
    const rest = server.answer.on.bind(server.answer);
    server.answer.on = (call) => {
      if (call.route === "POST /api/files/v1/files") landed = true;
      const months = landed ? ["2026-08", "2026-07"] : ["2026-07"];
      if (call.route === "GET /api/photos/v1/timeline/buckets")
        return Response.json({
          buckets: months.map((key) => ({
            key,
            count: 1,
            etag: `"${key}"`,
          })),
        });
      const month = call.route.split("/timeline/buckets/")[1];
      return month
        ? Response.json({
            items: [asset(month === "2026-07" ? 1 : 2, month)],
          })
        : rest(call);
    };
    await fireEvent.click(await found(element, "Select"));
    const tile = await waitFor(() => {
      const at = element.querySelector<HTMLElement>("[role=option]");
      if (!at) throw new Error("no tile");
      return at;
    });
    await fireEvent.click(tile);
    const scroller = element.querySelector<HTMLElement>("[role=listbox]");
    if (!scroller) throw new Error("no timeline");
    scroller.scrollTop = 100;
    await fireEvent.scroll(scroller);
    await choose(element, [photo()]);
    const above = await waitFor(
      () => {
        const at = element.querySelector<HTMLElement>(
          '[data-month-key="2026-08"]',
        );
        if (!at) throw new Error("not read yet");
        return at;
      },
      { timeout: 4000 },
    );
    await waitFor(() => {
      expect(scroller.scrollTop).toBe(100 + parseFloat(above.style.height));
    });
    expect(
      element
        .querySelector(`#${tile.id}`)
        ?.getAttribute("aria-selected"),
    ).toBe("true");
  }, 10_000);

  it("finished_upload_appears_on_the_open_timeline", async () => {
    const { server, element } = open();
    const asset = {
      id: "stube:photos:asset:00000000-0000-7000-8000-000000000001",
      taken_local: "2026-07-12T10:00:00",
      w: 1200,
      h: 800,
      kind: "photo",
      favourite: false,
      archived: false,
      thumbhash: null,
      thumb_v: "v1",
    };
    let landed = false;
    const rest = server.answer.on.bind(server.answer);
    server.answer.on = (call) => {
      if (call.route === "POST /api/files/v1/files") landed = true;
      if (!landed) return rest(call);
      if (call.route === "GET /api/photos/v1/timeline/buckets")
        return Response.json({
          buckets: [{ key: "2026-07", count: 1, etag: '"b"' }],
        });
      return call.route === "GET /api/photos/v1/timeline/buckets/2026-07"
        ? Response.json({ items: [asset] })
        : rest(call);
    };
    await found(element, "Upload");
    expect(element.textContent).toContain("No photos yet");
    await choose(element, [photo()]);
    // No reload, no focus, no event: the timeline reads itself.
    await waitFor(
      () => {
        expect(element.querySelectorAll("[role=option]")).toHaveLength(1);
      },
      { timeout: 4000 },
    );
  });

  it("clear_list_takes_the_panel_away", async () => {
    const { element } = open();
    await found(element, "Upload");
    await choose(element, [photo()]);
    await uploads.idle();
    // Rows of an earlier test may still be on screen until the panel redraws.
    await waitFor(() => {
      expect(element.textContent).toContain("1 of 1 uploaded");
    });
    await fireEvent.click(await found(element, "Clear list"));
    await waitFor(() => {
      expect(element.querySelector('[aria-label="Uploads"]')).toBeNull();
    });
  });

  it("focus_after_a_switch_keeps_the_page_home", async () => {
    const { server, element } = open();
    await found(element, "Upload");
    const rest = server.answer.on.bind(server.answer);
    server.answer.on = (call) =>
      call.route === "GET /api/files/v1/spaces"
        ? Response.json({
            items: [{ kind: "home", root: "stube:files:folder:other" }],
          })
        : rest(call);
    window.dispatchEvent(new Event("focus"));
    await tick();
    await choose(element, [photo()]);
    await uploads.idle();
    await waitFor(() => {
      expect(element.textContent).toContain("Reload this page");
    });
    expect(server.routes("POST ")).toEqual([]);
  });

  it("drop_uploads_files", async () => {
    const { server, element } = open();
    await found(element, "Upload");
    // False: the browser's own handling, which would open the file, is prevented.
    expect(await drop(element, [photo()])).toBe(false);
    await uploads.idle();
    expect(server.routes(FILES)).toHaveLength(1);
  });

  it("no_home_space_no_upload", async () => {
    const { server, element } = open({ home: false });
    await waitFor(() => {
      expect(server.routes("GET /api/files/v1/spaces")).toHaveLength(1);
    });
    await tick();
    expect(button(element, "Upload")).toBeNull();
    expect(await drop(element, [photo()])).toBe(false);
    await uploads.idle();
    expect(server.routes("POST ")).toEqual([]);
  });

  it("shared_home_asks_first", async () => {
    const { server, element } = open({ shared: [ROOT] });
    await found(element, "Upload");
    await choose(element, [photo()]);
    const anyway = await found(element, "Upload anyway");
    expect(element.textContent).toContain("Other people can see");
    expect(server.routes("POST ")).toEqual([]);
    await fireEvent.click(anyway);
    await uploads.idle();
    expect(server.routes(FILES)).toHaveLength(1);
  });

  it("closed_window_keeps_uploading", async () => {
    const { server, element, base, close } = open();
    let release: () => void = () => undefined;
    const held = new Promise<null>((resolve) => {
      release = () => {
        resolve(null);
      };
    });
    const rest = server.answer.on.bind(server.answer);
    server.answer.on = (call) =>
      call.route.startsWith("PATCH ") ? held : rest(call);
    await found(element, "Upload");
    await choose(element, [photo()]);
    await waitFor(() => {
      expect(server.routes("PATCH ")).toHaveLength(1);
    });
    close();
    release();
    await uploads.idle();
    expect(server.routes(FILES)).toHaveLength(1);
    expect(base.calls.progress.at(-1)).toEqual({
      taskId: "photos-upload",
      state: null,
    });
    expect(base.calls.progress.some((p) => p.state !== null)).toBe(true);
  });

  it("leaving_warns_only_while_uploading", async () => {
    const { element } = open();
    await found(element, "Upload");
    expect(leaving()).toBe(false);
    await choose(element, [photo()]);
    expect(leaving()).toBe(true);
    await uploads.idle();
    expect(leaving()).toBe(false);
  });
});
