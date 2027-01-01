import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { pathId } from "../src/api.ts";
import { mount } from "./mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  longFolder,
  node,
  problem,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Docs");
const ARCHIVE = node(folderId(4), "Archive");
const DISK = node(folderId(7), "Backup disk", { origin: "external" });
const A = node(fileId(31), "a.pdf");
const B = node(fileId(32), "b.pdf");
const ON_DISK = node(fileId(41), "d.pdf", { origin: "external" });
const MARKER = "application/x-stube-files-clip";

interface Sent {
  readonly key: string;
  readonly body: unknown;
}

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** A clipboard as the browser hands one to a copy, cut or paste event. */
function clipboard(data: Record<string, string> = {}, files: File[] = []) {
  const held = new Map(Object.entries(data));
  return {
    files,
    items: [],
    get types() {
      return [...held.keys()];
    },
    setData: (type: string, value: string) => {
      held.set(type, value);
    },
    getData: (type: string) => held.get(type) ?? "",
    held,
  };
}

/**
 * A Files window on Docs; moves and copies are answered and recorded. `answer` replies to one
 * of them, `account` signs the window in as another account.
 */
function open(
  options: {
    route?: string;
    docs?: readonly (typeof A)[];
    archive?: readonly (typeof A)[];
    answer?: (sent: Sent) => Response | undefined;
    api?: Record<string, unknown>;
    account?: string;
  } = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const sent: Sent[] = [];
  const answer = async (request: Request): Promise<Response> => {
    const url = new URL(request.url);
    const entry: Sent = {
      key: `${request.method} ${decodeURIComponent(url.pathname)}`,
      body: (await request.json()) as unknown,
    };
    sent.push(entry);
    return options.answer?.(entry) ?? Response.json({}, { status: 200 });
  };
  const routes: Record<string, unknown> = {
    ...SPACES,
    ...folder(ROOT, [DOCS]),
    ...folder(DOCS, options.docs ?? [ARCHIVE, A, B], [ROOT]),
    ...folder(ARCHIVE, options.archive ?? [], [ROOT, DOCS]),
    ...folder(DISK, [ON_DISK], [ROOT]),
    ...options.api,
  };
  for (const n of [A, B, ARCHIVE, ON_DISK]) {
    routes[`PATCH /api/files/v1/nodes/${pathId(n.id)}`] = answer;
    routes[`POST /api/files/v1/nodes/${pathId(n.id)}/copy`] = answer;
  }
  const ctx = filesContext({
    route: options.route ?? `/folder/${DOCS.id}`,
    api: routes,
    ...(options.account ? { session: { accountId: options.account } } : {}),
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const root = (): HTMLElement => {
    const found = el.querySelector<HTMLElement>(".files");
    if (!found) throw new Error("no window root");
    return found;
  };
  return {
    el,
    ctx,
    sent,
    root,
    list: (): Promise<HTMLElement> =>
      waitFor(() => {
        const list = el.querySelector<HTMLElement>("[role=listbox]");
        if (!list?.querySelector("[data-node]")) throw new Error("no rows");
        return list;
      }),
    /** Selects the rows `nodes` with Ctrl held, as a person would. */
    select: async (...nodes: (typeof A)[]) => {
      for (const n of nodes) {
        const row = await waitFor(() => {
          const found = el
            .querySelector(`[data-node="${n.id}"]`)
            ?.closest<HTMLElement>("[role=option]");
          if (!found) throw new Error(`no row for ${n.name}`);
          return found;
        });
        fireEvent.click(row, { ctrlKey: true });
      }
    },
    /** Shows `to` in this window and waits until it is the folder on screen. */
    goto: async (to: typeof DOCS) => {
      ctx.navigate(`/folder/${to.id}`);
      await waitFor(() => {
        expect(
          el.querySelector("nav[aria-label=Breadcrumb]")?.textContent,
        ).toContain(to.name);
      });
    },
    toasts: () => ctx.calls.toast.map((t) => t.message),
  };
}

/** Selects, then cuts or copies; answers the clipboard the browser would hold. */
async function take(
  win: ReturnType<typeof open>,
  kind: "cut" | "copy",
  ...nodes: (typeof A)[]
) {
  await win.list();
  await win.select(...nodes);
  const data = clipboard();
  const list = await win.list();
  const proceeded =
    kind === "cut"
      ? fireEvent.cut(list, { clipboardData: data })
      : fireEvent.copy(list, { clipboardData: data });
  return { data, proceeded };
}

const patch = (n: typeof A, parent: string): Sent => ({
  key: `PATCH /api/files/v1/nodes/${pathId(n.id)}`,
  body: { parent },
});
const copy = (n: typeof A, parent: string): Sent => ({
  key: `POST /api/files/v1/nodes/${pathId(n.id)}/copy`,
  body: { parent, on_conflict: "rename" },
});

describe("Files clipboard", () => {
  it("cut_and_paste_moves_between_folders", async () => {
    const win = open();
    const { data, proceeded } = await take(win, "cut", A, B);

    // Cutting only marks: nothing is sent, nothing leaves the list.
    expect(proceeded).toBe(false);
    expect(data.held.get(MARKER)).toBeTruthy();
    expect(win.sent).toEqual([]);
    expect(win.el.querySelector(`[data-node="${A.id}"]`)).not.toBeNull();
    expect(win.toasts().at(-1)).toBe(
      "2 items cut. Open a folder and paste to move them.",
    );

    await win.goto(ARCHIVE);
    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.sent).toEqual([patch(A, ARCHIVE.id), patch(B, ARCHIVE.id)]);
    });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe("2 items moved to Archive.");
    });

    // The cut is spent: a second paste moves nothing.
    fireEvent.paste(win.root(), { clipboardData: data });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.sent).toHaveLength(2);
  });

  it("cut_in_one_window_pastes_in_another", async () => {
    const from = open();
    const to = open({ route: `/folder/${ARCHIVE.id}` });
    const { data } = await take(from, "cut", A);
    await waitFor(() => {
      expect(to.el.querySelector(".content")).not.toBeNull();
    });
    fireEvent.paste(to.root(), { clipboardData: data });
    await waitFor(() => {
      expect(to.sent).toEqual([patch(A, ARCHIVE.id)]);
    });
    expect(from.sent).toEqual([]);
  });

  it("copy_and_paste_copies_and_can_paste_again", async () => {
    const win = open();
    const { data, proceeded } = await take(win, "copy", A);
    expect(proceeded).toBe(false);
    expect(win.sent).toEqual([]);

    await win.goto(ARCHIVE);
    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.sent).toEqual([copy(A, ARCHIVE.id)]);
    });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe("a.pdf copied to Archive.");
    });

    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.sent).toEqual([copy(A, ARCHIVE.id), copy(A, ARCHIVE.id)]);
    });
  });

  it("paste_denied_reports_the_refusal_and_keeps_the_cut", async () => {
    let allowed = false;
    const win = open({
      answer: () =>
        allowed
          ? undefined
          : problem(403, "about:blank#forbidden", "Forbidden"),
    });
    const { data } = await take(win, "cut", A);
    await win.goto(ARCHIVE);

    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe("a.pdf could not be moved: Forbidden");
    });
    expect(win.ctx.calls.toast.at(-1)?.opts?.kind).toBe("error");

    // The cut is kept, so the person can try again once access is given.
    allowed = true;
    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.sent).toEqual([patch(A, ARCHIVE.id), patch(A, ARCHIVE.id)]);
    });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe("a.pdf moved to Archive.");
    });
  });

  it("paste_of_an_item_that_is_gone_says_so_and_forgets_it", async () => {
    const win = open({
      answer: (sent) =>
        sent.key.endsWith(pathId(A.id))
          ? problem(404, "about:blank#not-found", "Not found")
          : undefined,
    });
    const { data } = await take(win, "cut", A, B);
    await win.goto(ARCHIVE);

    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.toasts()).toEqual(
        expect.arrayContaining([
          "a.pdf could not be moved: Not found",
          "b.pdf moved to Archive.",
        ]),
      );
    });

    // The vanished item is not kept for another try.
    fireEvent.paste(win.root(), { clipboardData: data });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.sent).toHaveLength(2);
  });

  it("cut_back_into_the_same_folder_moves_nothing", async () => {
    const win = open();
    const { data } = await take(win, "cut", A);
    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe(
        "These items are already in this folder.",
      );
    });
    expect(win.sent).toEqual([]);
  });

  it("cut_back_into_a_long_folder_moves_nothing_where_the_row_is_not_loaded", async () => {
    const source = open();
    const { data } = await take(source, "cut", B);
    // B is the last of 301 rows, and one page is loaded.
    const rows = Array.from({ length: 300 }, (_, i) =>
      node(fileId(1000 + i), `a-${String(i).padStart(3, "0")}`),
    );
    const win = open({ api: longFolder(DOCS, () => [...rows, B], [ROOT]) });
    await win.list();
    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe(
        "These items are already in this folder.",
      );
    });
    expect(win.sent).toEqual([]);
  });

  it("paste_into_an_external_disk_is_refused", async () => {
    const win = open();
    const { data } = await take(win, "copy", A);
    await win.goto(DISK);
    fireEvent.paste(win.root(), { clipboardData: data });
    await waitFor(() => {
      expect(win.toasts().at(-1)).toBe(
        "Backup disk is on an external disk, which is read-only here.",
      );
    });
    expect(win.sent).toEqual([]);
  });

  it("cut_of_items_on_an_external_disk_is_refused_and_copy_is_not", async () => {
    const win = open({ route: `/folder/${DISK.id}` });
    const cut = await take(win, "cut", ON_DISK);
    expect(cut.proceeded).toBe(true);
    expect(cut.data.held.has(MARKER)).toBe(false);
    expect(win.toasts().at(-1)).toBe(
      "d.pdf is on an external disk, which is read-only here.",
    );
    // The item is still selected: copying it is allowed.
    const data = clipboard();
    expect(fireEvent.copy(await win.list(), { clipboardData: data })).toBe(
      false,
    );
    expect(data.held.has(MARKER)).toBe(true);
  });

  it("text_editing_keeps_its_own_copy_cut_and_paste", async () => {
    const win = open();
    await win.list();
    await win.select(A);
    const input = document.createElement("input");
    win.root().append(input);
    const data = clipboard();
    for (const send of [fireEvent.copy, fireEvent.cut]) {
      expect(send(input, { clipboardData: data })).toBe(true);
    }
    expect(data.held.size).toBe(0);

    // A paste into a text field never moves what was cut elsewhere.
    const cut = await take(win, "cut", B);
    expect(fireEvent.paste(input, { clipboardData: cut.data })).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.sent).toEqual([]);
  });

  it("copy_with_nothing_selected_is_left_to_the_browser", async () => {
    const win = open();
    const list = await win.list();
    const data = clipboard();
    expect(fireEvent.copy(list, { clipboardData: data })).toBe(true);
    expect(data.held.size).toBe(0);
  });

  it("pasted_external_files_are_not_a_paste_of_the_copy", async () => {
    const win = open();
    await take(win, "copy", A);
    const file = new File(["x"], "shot.png", { type: "image/png" });
    // Files copied outside Stube carry no marker; the upload paste (upload-window.test.ts) takes them.
    const outside = clipboard({}, [file]);
    fireEvent.paste(win.root(), { clipboardData: outside });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.sent).toEqual([]);
  });

  it("clipboard_data_that_stube_did_not_write_is_ignored", async () => {
    const win = open({ route: `/folder/${ARCHIVE.id}` });
    await take(open(), "copy", A);
    for (const data of [
      clipboard({ "text/plain": A.id }),
      clipboard({ [MARKER]: "guessed" }),
      clipboard({
        [MARKER]: JSON.stringify([{ id: A.id, type: "files/file" }]),
      }),
      clipboard({
        "application/x-stube-object": JSON.stringify({
          v: 1,
          items: [{ id: A.id, type: "files/file" }],
        }),
      }),
    ]) {
      expect(fireEvent.paste(win.root(), { clipboardData: data })).toBe(true);
    }
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.sent).toEqual([]);
  });

  it("a_copy_does_not_survive_into_another_account", async () => {
    const mine = open();
    const { data } = await take(mine, "cut", A);
    const theirs = open({
      route: `/folder/${ARCHIVE.id}`,
      account: "stube:core:account:00000000-0000-7000-8000-0000000000ff",
    });
    expect(fireEvent.paste(theirs.root(), { clipboardData: data })).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(theirs.sent).toEqual([]);
  });

  it("an_older_cut_does_not_paste_after_a_newer_copy", async () => {
    const win = open();
    const first = await take(win, "cut", A);
    await win.select(A); // clears a.pdf from the selection again
    const second = await take(win, "copy", B);
    await win.goto(ARCHIVE);
    expect(fireEvent.paste(win.root(), { clipboardData: first.data })).toBe(
      true,
    );
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.sent).toEqual([]);
    fireEvent.paste(win.root(), { clipboardData: second.data });
    await waitFor(() => {
      expect(win.sent).toEqual([copy(B, ARCHIVE.id)]);
    });
  });

  it("selected_rows_enable_copy_and_cut_in_browsers_that_ask_first", async () => {
    // Chromium and Safari send copy and cut for a row only when "beforecopy" and "beforecut" are cancelled.
    const win = open();
    const list = await win.list();
    const asked = (type: string) =>
      !fireEvent(list, new Event(type, { bubbles: true, cancelable: true }));
    expect([asked("beforecopy"), asked("beforecut")]).toEqual([false, false]);
    await win.select(A);
    expect([asked("beforecopy"), asked("beforecut")]).toEqual([true, true]);
  });

  it("focus_stays_in_the_window_when_a_folder_opens", async () => {
    // The rows that had focus are replaced; paste must still reach the window.
    const win = open();
    (await win.list()).focus();
    await win.goto(ARCHIVE);
    await waitFor(() => {
      expect(win.root().contains(document.activeElement)).toBe(true);
    });
  });
});

it("preview_keeps_clipboard_commands_out_of_the_underlying_folder", async () => {
  const source = open({ docs: [A] });
  const { data } = await take(source, "cut", A);
  const folderWindow = open({ route: `/folder/${ARCHIVE.id}`, archive: [B] });
  const list = await folderWindow.list();
  list.focus();
  fireEvent.keyDown(list, { key: "Home" });
  fireEvent.keyDown(list, { key: " " });
  const preview = await waitFor(() => {
    const found = folderWindow.el.querySelector(".preview");
    if (!found) throw new Error("no preview");
    return found;
  });
  expect(fireEvent.paste(preview, { clipboardData: data })).toBe(true);
  expect(fireEvent.cut(preview, { clipboardData: clipboard() })).toBe(true);
  expect(fireEvent.copy(preview, { clipboardData: clipboard() })).toBe(true);
  expect(folderWindow.sent).toEqual([]);
  fireEvent.keyDown(preview, { key: "Escape" });
  await waitFor(() => {
    expect(folderWindow.el.querySelector(".preview")).toBeNull();
  });
  fireEvent.paste(list, { clipboardData: data });
  await waitFor(() => {
    expect(folderWindow.sent).toEqual([patch(A, ARCHIVE.id)]);
  });
});
