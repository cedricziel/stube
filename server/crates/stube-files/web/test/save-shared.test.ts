import type { ApiAccess, Intent } from "@stube/sdk";
import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { uploads } from "../src/upload.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  nodePath,
  node,
  problem,
} from "./fixtures.ts";
import { type CreatedFile, fakeServer, fileOf } from "./upload-server.ts";

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Docs");
const ARCHIVE = node(folderId(4), "Archive");
const DISK = node(folderId(5), "Disk", { origin: "external" });

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  vi.useRealTimers();
  for (const off of cleanup.splice(0)) await off();
  await uploads.idle();
  document.body.replaceChildren();
});

interface Create extends CreatedFile {
  readonly key: string | null;
}

interface Options {
  /** Replaces the answer to a create; undefined lets it succeed. */
  readonly create?: (body: Create) => Response | Promise<Response> | undefined;
  /** `<permission> <object>` the caller lacks, read on every check. */
  readonly denied?: () => readonly string[];
  /** Answers the stat of Docs, as a folder that vanished does. */
  readonly docs?: () => Response | undefined;
  /** What the host put in the share's `uploads`: files it already uploaded, as claims. */
  readonly uploads?: readonly unknown[];
}

/** A Files window opened at its share target with `files`. */
async function open(files: readonly File[] | null, options: Options = {}) {
  const el = document.createElement("div");
  document.body.append(el);
  const server = fakeServer();
  const keys: string[] = [];
  const checked: string[] = [];
  const base = filesContext({
    route: "/save",
    ...(files || options.uploads
      ? {
          intent: {
            kind: "share",
            ...(files ? { files } : {}),
            ...(options.uploads ? { uploads: options.uploads } : {}),
          } as Intent,
        }
      : {}),
    api: {
      ...SPACES,
      ...folder(ROOT, [DOCS, ARCHIVE, DISK]),
      ...folder(DOCS, [], [ROOT]),
      ...folder(ARCHIVE, [], [ROOT]),
      ...folder(DISK, [], [ROOT]),
      [nodePath(DOCS.id)]: () => options.docs?.() ?? Response.json(DOCS),
      "POST /api/v1/authz/check": async (request: Request) => {
        const { permission, object } = (await request.json()) as {
          permission: string;
          object: string;
        };
        checked.push(`${permission} ${object}`);
        return Response.json({
          allowed: !options.denied?.().includes(`${permission} ${object}`),
        });
      },
    },
  });
  const api: ApiAccess = {
    mediaUrl: (path) => base.api.mediaUrl(path),
    fetch: async (path, init) => {
      if (init?.method === "POST" && path === "/api/files/v1/files") {
        const body = JSON.parse(init.body as string) as CreatedFile;
        const key = new Headers(init.headers).get("Idempotency-Key");
        if (key) keys.push(key);
        const answer = await options.create?.({ ...body, key });
        if (answer) return answer;
      }
      return path.startsWith("/api/v1/uploads") ||
        (init?.method === "POST" && path.startsWith("/api/files/v1/f"))
        ? server.api.fetch(path, init)
        : base.api.fetch(path, init);
    },
  };
  const handle = mount(el, { ...base, api });
  cleanup.push(() => handle.unmount());
  // The screen is loaded when it is opened.
  await waitFor(() => {
    expect(el.querySelector("h1, h2, button")).not.toBeNull();
  });
  return { el, ctx: base, server, keys, checked };
}

const button = (el: HTMLElement, name: string): HTMLButtonElement => {
  const found = [...el.querySelectorAll("button")].find(
    (b) =>
      b.getAttribute("aria-label") === name || b.textContent.trim() === name,
  );
  if (!found) throw new Error(`no button ${name}: ${el.textContent}`);
  return found;
};
const folderRow = (el: HTMLElement, name: string) =>
  waitFor(() => {
    const found = [
      ...el.querySelectorAll<HTMLButtonElement>("[data-dest]"),
    ].find((b) => b.textContent.trim() === name);
    if (!found) throw new Error(`no folder ${name}: ${el.textContent}`);
    return found;
  });
const where = (el: HTMLElement) =>
  el.querySelector(".where strong")?.textContent.trim();
/** Opens `name` below the folder shown and waits until it is the destination. */
async function enter(el: HTMLElement, name: string): Promise<void> {
  fireEvent.click(await folderRow(el, name));
  await waitFor(() => {
    expect(where(el)).toMatch(new RegExp(`${name}$`));
  });
}
const saveHere = (el: HTMLElement) => button(el, "Save here");
const alert = (el: HTMLElement) =>
  el.querySelector("[role=alert]")?.textContent;
const settled = (el: HTMLElement, text: RegExp) =>
  waitFor(() => {
    expect(el.querySelector("[role=status]")?.textContent).toMatch(text);
  });

const PDF = (name = "scan.pdf") => fileOf(name, 12);

describe("Files saves shared files", () => {
  it("save_shared_pdf_creates_it_in_the_chosen_folder", async () => {
    const { el, ctx, server } = await open([PDF()]);
    expect(el.textContent).toContain("scan.pdf");
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    expect(await axeViolations(el)).toEqual([]);

    fireEvent.click(saveHere(el));
    await settled(el, /1 file saved to Docs\./);
    expect(server.files).toMatchObject([
      { name: "scan.pdf", parent: DOCS.id, on_conflict: "rename" },
    ]);
    expect(ctx.calls.progress.map((p) => p.taskId)).toContain("files-upload");

    fireEvent.click(button(el, "Open folder"));
    expect(ctx.calls.navigate).toEqual([
      { path: `/folder/${DOCS.id}`, replace: false },
    ]);
  });

  it("cancel_during_folder_check_starts_no_upload", async () => {
    const { el, server } = await open([PDF()]);
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    const add = vi.spyOn(uploads, "add");
    try {
      fireEvent.click(saveHere(el));
      fireEvent.click(button(el, "Cancel"));
      // Let both folder checks finish, even if closing the window takes longer.
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(add).not.toHaveBeenCalled();
      expect(server.log).toEqual([]);
    } finally {
      add.mockRestore();
    }
  });

  it("cancel_sends_nothing", async () => {
    const { el, ctx, server } = await open([PDF()]);
    await enter(el, "Docs");
    fireEvent.click(button(el, "Cancel"));
    await waitFor(() => {
      expect(ctx.calls.window).toContainEqual(["close"]);
    });
    expect(server.log).toEqual([]);
  });

  it("viewer_and_external_folders_cannot_be_saved_to", async () => {
    const { el, server } = await open([PDF()], {
      denied: () => [`edit ${DOCS.id}`],
    });
    await enter(el, "Docs");
    await waitFor(() => {
      expect(el.textContent).toContain(
        "You don't have permission to add files to Docs.",
      );
    });
    expect(saveHere(el).disabled).toBe(true);

    fireEvent.click(button(el, "Up"));
    await enter(el, "Disk");
    expect(el.textContent).toContain(
      "Disk is on an external disk, which is read-only here.",
    );
    expect(saveHere(el).disabled).toBe(true);
    expect(server.log).toEqual([]);
  });

  it("access_lost_after_choosing_uploads_nothing", async () => {
    let denied: readonly string[] = [];
    const { el, server } = await open([PDF()], { denied: () => denied });
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });

    denied = [`edit ${DOCS.id}`];
    fireEvent.click(saveHere(el));
    await waitFor(() => {
      expect(alert(el)).toBe(
        "You no longer have permission to add files to Docs.",
      );
    });
    expect(server.log).toEqual([]);

    // Another folder is still a choice.
    fireEvent.click(button(el, "Up"));
    await enter(el, "Archive");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    fireEvent.click(saveHere(el));
    await settled(el, /saved to Archive/);
    expect(server.files.map((f) => f.parent)).toEqual([ARCHIVE.id]);
  });

  it("deleted_folder_uploads_nothing", async () => {
    let gone = false;
    const { el, server } = await open([PDF()], {
      docs: () =>
        gone
          ? problem(404, "urn:stube:problem:not-found", "Not found")
          : undefined,
    });
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    gone = true;
    fireEvent.click(saveHere(el));
    await waitFor(() => {
      expect(alert(el)).toBe("Docs no longer exists.");
    });
    expect(server.log).toEqual([]);
  });

  it("refused_file_offers_try_again_and_another_folder", async () => {
    let refuse = true;
    const { el, server } = await open([PDF("a.pdf"), PDF("b.pdf")], {
      create: (body) =>
        refuse && body.name === "b.pdf"
          ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
          : undefined,
    });
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    fireEvent.click(saveHere(el));
    await settled(el, /1 file could not be saved to Docs/);
    expect(server.files.map((f) => f.name)).toEqual(["a.pdf"]);
    expect(el.textContent).toContain("Forbidden");
    expect(button(el, "Try again: b.pdf")).toBeTruthy();

    refuse = false;
    fireEvent.click(button(el, "Choose another folder"));
    await waitFor(() => {
      expect(el.textContent).toContain("1 file: b.pdf");
    });
    expect(el.textContent).toContain("1 file saved to Docs.");
    fireEvent.click(button(el, "Up"));
    await enter(el, "Archive");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    fireEvent.click(saveHere(el));
    await settled(el, /1 file saved to Archive/);
    expect(server.files.map((f) => [f.name, f.parent])).toEqual([
      ["a.pdf", DOCS.id],
      ["b.pdf", ARCHIVE.id],
    ]);
  });

  it("same_name_is_renamed_not_replaced", async () => {
    const { el, server, keys } = await open([PDF(), PDF()]);
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    fireEvent.click(saveHere(el));
    await settled(el, /2 files saved to Docs/);
    expect(server.files.map((f) => f.on_conflict)).toEqual([
      "rename",
      "rename",
    ]);
    // Two creates, two keys: the second file is not the first one's retry.
    expect(new Set(keys).size).toBe(2);
  });

  it("try_again_after_lost_create_makes_one_file", async () => {
    const stored = new Map<string, Response>();
    let lose = true;
    const { el, server, keys } = await open([PDF()], {
      create: (body) => {
        const key = body.key ?? "";
        if (stored.has(key)) return stored.get(key)?.clone();
        if (!lose) return undefined;
        // The server creates the file; the answer never arrives.
        lose = false;
        server.files.push(body);
        stored.set(
          key,
          Response.json({ id: "stube:files:file:x" }, { status: 201 }),
        );
        throw new TypeError("network down");
      },
    });
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    fireEvent.click(saveHere(el));
    fireEvent.click(await waitFor(() => button(el, "Try again: scan.pdf")));
    await settled(el, /1 file saved to Docs/);
    expect(server.files).toHaveLength(1);
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
  });

  it("second_save_activation_is_ignored", async () => {
    const { el, server } = await open([PDF()]);
    await enter(el, "Docs");
    await waitFor(() => {
      expect(saveHere(el).disabled).toBe(false);
    });
    const save = saveHere(el);
    fireEvent.click(save);
    fireEvent.click(save);
    await settled(el, /1 file saved to Docs/);
    expect(server.files).toHaveLength(1);
    expect(server.uploads.size).toBe(1);
  });

  it.each([
    ["no_share_intent_offers_open_files", null],
    ["an_empty_share_offers_open_files", []],
  ])("%s", async (_name, files) => {
    const { el, ctx, server } = await open(files);
    expect(el.textContent).toContain("Nothing to save");
    fireEvent.click(button(el, "Open Files"));
    expect(ctx.calls.navigate).toEqual([{ path: "/", replace: false }]);
    expect(server.log).toEqual([]);
  });

  describe("claimed uploads from the Android host", () => {
    const HASH = "cd".repeat(32);
    const claim = (name: string, expires = "2099-01-01T00:00:00Z") => ({
      name,
      type: "application/pdf",
      blake3: HASH,
      size: 2048,
      claimExpiresAt: expires,
    });
    const ready = async (el: HTMLElement, name = "Docs") => {
      await enter(el, name);
      await waitFor(() => {
        expect(saveHere(el).disabled).toBe(false);
      });
    };

    it("shared_claim_is_saved_without_a_second_upload", async () => {
      const { el, ctx, server } = await open(null, {
        uploads: [claim("scan.pdf")],
      });
      expect(el.textContent).toContain("scan.pdf");
      await ready(el);
      expect(await axeViolations(el)).toEqual([]);

      fireEvent.click(saveHere(el));
      await settled(el, /1 file saved to Docs\./);
      expect(server.files).toEqual([
        {
          parent: DOCS.id,
          name: "scan.pdf",
          blob: HASH,
          media_type: "application/pdf",
          on_conflict: "rename",
        },
      ]);
      expect(server.log).toEqual(["POST /api/files/v1/files"]);
      expect(ctx.calls.progress).toEqual([]);
    });

    it("claim_cannot_be_saved_into_a_folder_the_person_may_not_edit", async () => {
      const { el, server } = await open(null, {
        uploads: [claim("scan.pdf")],
        denied: () => [`edit ${DOCS.id}`],
      });
      await enter(el, "Docs");
      await waitFor(() => {
        expect(el.textContent).toContain(
          "You don't have permission to add files to Docs.",
        );
      });
      expect(saveHere(el).disabled).toBe(true);
      expect(server.log).toEqual([]);
    });

    it("refused_claim_is_retried_in_another_folder_and_files_and_claims_mix", async () => {
      let refuse = true;
      const { el, server } = await open([PDF("a.pdf")], {
        uploads: [claim("b.pdf")],
        create: (body) =>
          refuse && body.name === "b.pdf"
            ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
            : undefined,
      });
      await ready(el);
      fireEvent.click(saveHere(el));
      await settled(el, /1 file could not be saved to Docs/);
      expect(server.files.map((f) => f.name)).toEqual(["a.pdf"]);
      expect(button(el, "Try again: b.pdf")).toBeTruthy();

      refuse = false;
      fireEvent.click(button(el, "Choose another folder"));
      await waitFor(() => {
        expect(el.textContent).toContain("1 file: b.pdf");
      });
      fireEvent.click(button(el, "Up"));
      await ready(el, "Archive");
      fireEvent.click(saveHere(el));
      await settled(el, /1 file saved to Archive/);
      expect(
        server.files.map((f) => [f.name, f.parent, f.blob === HASH]),
      ).toEqual([
        ["a.pdf", DOCS.id, false],
        ["b.pdf", ARCHIVE.id, true],
      ]);
      // Only a.pdf's bytes went up.
      expect(server.uploads.size).toBe(1);
    });

    it("double_activation_creates_each_claim_once", async () => {
      const { el, server } = await open(null, {
        uploads: [claim("a.pdf"), claim("b.pdf")],
      });
      await ready(el);
      const save = saveHere(el);
      fireEvent.click(save);
      fireEvent.click(save);
      await settled(el, /2 files saved to Docs/);
      expect(server.files.map((f) => f.name)).toEqual(["a.pdf", "b.pdf"]);
    });

    it("lost_claim_create_answer_makes_one_file", async () => {
      const stored = new Map<string, Response>();
      let lose = true;
      const { el, server, keys } = await open(null, {
        uploads: [claim("scan.pdf")],
        create: (body) => {
          const key = body.key ?? "";
          if (stored.has(key)) return stored.get(key)?.clone();
          if (!lose) return undefined;
          lose = false;
          server.files.push(body);
          stored.set(
            key,
            Response.json({ id: "stube:files:file:x" }, { status: 201 }),
          );
          throw new TypeError("network down");
        },
      });
      await ready(el);
      fireEvent.click(saveHere(el));
      fireEvent.click(await waitFor(() => button(el, "Try again: scan.pdf")));
      await settled(el, /1 file saved to Docs/);
      expect(server.files).toHaveLength(1);
      expect(keys).toHaveLength(2);
      expect(keys[0]).toBe(keys[1]);
    });

    it("expired_claims_are_left_out_and_say_to_share_again", async () => {
      const { el, server } = await open(null, {
        uploads: [claim("new.pdf"), claim("old.pdf", "2020-01-01T00:00:00Z")],
      });
      expect(el.textContent).toContain("1 file: new.pdf");
      expect(el.textContent).toContain(
        "1 shared file expired. Share it to Files again from the other app.",
      );
      await ready(el);
      fireEvent.click(saveHere(el));
      await settled(el, /1 file saved to Docs/);
      expect(server.files.map((f) => f.name)).toEqual(["new.pdf"]);
    });

    it("only_expired_claims_offer_nothing_to_save", async () => {
      const { el, ctx, server } = await open(null, {
        uploads: [claim("old.pdf", "2020-01-01T00:00:00Z")],
      });
      expect(el.textContent).toContain("Nothing left to save");
      expect(el.textContent).toContain("Share it to Files again");
      expect(el.querySelector("[data-dest]")).toBeNull();
      fireEvent.click(button(el, "Open Files"));
      expect(ctx.calls.navigate).toEqual([{ path: "/", replace: false }]);
      expect(server.log).toEqual([]);
    });

    it("claim_that_ends_while_choosing_is_not_retried", async () => {
      vi.useFakeTimers({ toFake: ["Date"] });
      vi.setSystemTime(Date.UTC(2026, 11, 19, 12));
      const { el, server } = await open(null, {
        uploads: [claim("scan.pdf", "2026-12-19T13:00:00Z")],
      });
      await ready(el);
      vi.setSystemTime(Date.UTC(2026, 11, 19, 14));

      fireEvent.click(saveHere(el));
      await settled(el, /1 file could not be saved to Docs/);
      expect(el.textContent).toContain(
        "The shared file expired. Share it to Files again.",
      );
      expect(server.log).toEqual([]);
      const names = [...el.querySelectorAll("button")].map((b) =>
        b.textContent.trim(),
      );
      expect(names).not.toContain("Try again");
      expect(names).not.toContain("Choose another folder");
    });

    it("another_folder_takes_only_the_claims_that_can_still_be_saved", async () => {
      vi.useFakeTimers({ toFake: ["Date"] });
      vi.setSystemTime(Date.UTC(2026, 11, 19, 12));
      const { el } = await open(null, {
        uploads: [
          claim("gone.pdf", "2026-12-19T13:00:00Z"),
          claim("refused.pdf"),
        ],
        create: () => problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      });
      await ready(el);
      vi.setSystemTime(Date.UTC(2026, 11, 19, 14));
      fireEvent.click(saveHere(el));
      await settled(el, /2 files could not be saved to Docs/);
      expect(el.querySelector('[aria-label="Try again: gone.pdf"]')).toBeNull();
      expect(button(el, "Try again: refused.pdf")).toBeTruthy();

      fireEvent.click(button(el, "Choose another folder"));
      await waitFor(() => {
        expect(el.textContent).toContain("1 file: refused.pdf");
      });
      expect(el.textContent).toContain(
        "1 shared file could not be saved. Share it to Files again from the other app.",
      );
    });

    it("claim_the_server_does_not_know_says_to_share_again", async () => {
      const { el } = await open(null, {
        uploads: [claim("scan.pdf")],
        create: () => problem(404, "urn:stube:problem:not-found", "Not found"),
      });
      await ready(el);
      fireEvent.click(saveHere(el));
      await settled(el, /1 file could not be saved to Docs/);
      expect(el.textContent).toContain(
        "The shared file is no longer available. Share it to Files again.",
      );
      expect(el.querySelector('[aria-label="Try again: scan.pdf"]')).toBeNull();
    });

    it("unreadable_claims_are_skipped_and_said", async () => {
      const { el } = await open(null, {
        uploads: [
          claim("ok.pdf"),
          {
            name: "bad.pdf",
            blake3: "xyz",
            size: 1,
            type: "",
            claimExpiresAt: "x",
          },
          "nope",
        ],
      });
      expect(el.textContent).toContain("1 file: ok.pdf");
      expect(el.textContent).toContain(
        "2 shared files could not be read. Share them to Files again from the other app.",
      );
    });
  });
});
