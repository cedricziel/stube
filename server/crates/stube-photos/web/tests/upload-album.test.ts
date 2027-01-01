import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { albumPath } from "../src/albums.ts";
import { uploads } from "../src/uploads.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { fakeServer } from "./upload-server.ts";

beforeAll(polyfillDialog);
afterEach(async () => {
  await uploads.idle();
});

const OWNER = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const SHARED = album(2, {
  title: "Lake",
  role: "contributor",
  owner: OWNER,
  shared: true,
});
const ADDS = "POST /api/photos/v1/albums/";
const UPLOADS = "POST /api/v1/uploads";

const photo = (name: string): File =>
  new File([name], name, { type: "image/jpeg", lastModified: 0 });

function show({
  role = "contributor",
  note = Promise.resolve(),
}: { role?: string; note?: Promise<void> } = {}) {
  const server = fakeServer();
  let details = 0;
  const audience = { everyone: false, accounts: [OWNER] };
  const detail = () =>
    json(
      detailOf(2, {
        title: "Lake",
        role,
        owner: OWNER,
        ...(role === "viewer" ? {} : { audience }),
      }),
    );
  const page = open(albumPath(SHARED.id), {
    albums: () => pageOf([SHARED]),
    other: (url, init) => {
      // The screen reads the album first, then the note before adding reads it again.
      if (/\/albums\/[^/]+$/.test(url.pathname)) {
        details += 1;
        return details === 1 ? undefined : note.then(detail);
      }
      if (url.pathname === "/api/v1/household/members")
        return json({ items: [], next_cursor: null });
      const upload =
        /^\/api\/(files|v1\/uploads|v1\/share|v1\/me\/households)/.test(
          url.pathname,
        ) ||
        url.pathname === "/api/photos/v1/assets/lookup" ||
        (init?.method === "POST" && url.pathname.endsWith("/assets"));
      return upload
        ? server.api.fetch(url.pathname + url.search, init)
        : undefined;
    },
    detail,
  });
  return { ...page, server };
}

const dialog = (): Promise<HTMLElement> =>
  screen.findByRole("dialog", { name: "Add photos to “Lake”" });

const choose = async (at: HTMLElement, files: File[]): Promise<void> => {
  const input = await waitFor(() => {
    const found = at.querySelector<HTMLInputElement>("input[type=file]");
    if (!found) throw new Error("no file input");
    return found;
  });
  await fireEvent.change(input, { target: { files } });
};

const confirm = (at: HTMLElement): HTMLButtonElement =>
  within(at).getByRole<HTMLButtonElement>("button", {
    name: /^Upload and add/,
  });

const drop = async (files: File[]): Promise<boolean> => {
  const section = await waitFor(() => {
    const found = document.querySelector("[data-album-detail] h1");
    if (!found) throw new Error("no album yet");
    return found;
  });
  return fireEvent.drop(section, {
    dataTransfer: { files, types: ["Files"] },
  });
};

/** The home check has answered, so the screen knows whether there is anywhere to upload to. */
/** Waits for the window to know where uploads go: the home space, then the household. */
const ready = async (server: ReturnType<typeof fakeServer>): Promise<void> => {
  await waitFor(() => {
    expect(server.routes("GET /api/v1/me/households").length).toBeGreaterThan(
      0,
    );
  });
  // Its answer is read a moment after the request.
  await new Promise((resolve) => setTimeout(resolve, 0));
};

const startAdding = async (): Promise<HTMLElement> => {
  await fireEvent.click(
    await screen.findByRole("button", { name: "Add photos" }),
  );
  return dialog();
};

describe("Upload into an album", () => {
  it("contributor_uploads_into_a_shared_album", async () => {
    const { server } = show();
    await ready(server);
    const at = await startAdding();
    await choose(at, [photo("a.jpg"), photo("b.jpg")]);
    await waitFor(() => {
      expect(confirm(at).disabled).toBe(false);
    });
    await fireEvent.click(confirm(at));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await uploads.idle();
    expect(uploads.items.map((item) => item.state)).toEqual(["done", "done"]);
    expect(server.routes(ADDS).length).toBeGreaterThan(0);
  });

  it("nothing_is_sent_before_the_note", async () => {
    let say: () => void = () => undefined;
    const note = new Promise<void>((resolve) => {
      say = resolve;
    });
    const { server } = show({ note });
    await ready(server);
    const at = await startAdding();
    await choose(at, [photo("a.jpg")]);
    expect(confirm(at).disabled).toBe(true);
    await fireEvent.click(confirm(at));
    expect(server.routes(UPLOADS)).toEqual([]);
    say();
    await waitFor(() => {
      expect(confirm(at).disabled).toBe(false);
    });
  });

  it("drop_opens_the_dialog_and_waits", async () => {
    const { server } = show();
    await ready(server);
    await screen.findByRole("button", { name: "Add photos" });
    expect(await drop([photo("a.jpg")])).toBe(false);
    const at = await dialog();
    expect(within(at).getByText("a.jpg")).toBeTruthy();
    await waitFor(() => {
      expect(confirm(at).disabled).toBe(false);
    });
    expect(server.routes(UPLOADS)).toEqual([]);
  });

  it("viewer_has_no_control_and_no_drop", async () => {
    const { server } = show({ role: "viewer" });
    await ready(server);
    expect(await drop([photo("a.jpg")])).toBe(false);
    await uploads.idle();
    expect(screen.queryByRole("button", { name: "Add photos" })).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(server.routes("POST ")).toEqual([]);
  });

  it("denied_add_is_told_and_retried_alone", async () => {
    const { server } = show();
    let refused = false;
    server.answer.on = (call) => {
      if (!call.route.startsWith(ADDS) || refused) return null;
      refused = true;
      return problem("Forbidden", 403, "urn:stube:problem:forbidden");
    };
    await ready(server);
    const at = await startAdding();
    await choose(at, [photo("a.jpg")]);
    await waitFor(() => {
      expect(confirm(at).disabled).toBe(false);
    });
    await fireEvent.click(confirm(at));
    expect(
      await screen.findByText("Uploaded, but you can’t add to this album"),
    ).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Retry a.jpg" }));
    await uploads.idle();
    expect(uploads.items[0]?.state).toBe("done");
    expect(server.routes(UPLOADS)).toHaveLength(1);
    expect(server.routes(ADDS)).toHaveLength(2);
  });
});
