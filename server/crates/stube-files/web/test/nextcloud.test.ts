import { fireEvent, within, waitFor } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import { inspect, manifest, type Directory } from "../src/nextcloud.ts";
import { mount } from "./mount.ts";
import { HOME, SPACES, filesContext, folder, node } from "./fixtures.ts";
import { axeViolations } from "./axe.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

const file = (name: string) => ({
  kind: "file",
  name,
  getFile: vi.fn(() => Promise.resolve(new File(["abc"], name))),
});
function directory(name: string, ...children: unknown[]) {
  return {
    kind: "directory",
    name,
    async *values() {
      yield* await Promise.resolve(children);
    },
  };
}
function denied(name: string) {
  return {
    ...directory(name),
    async *values() {
      yield await Promise.resolve(file("Partial"));
      throw new DOMException("private details", "NotAllowedError");
    },
  };
}

const ui = within(document.body);
async function preview(
  pick: () => Promise<unknown>,
  session = new AbortController(),
) {
  vi.stubGlobal("showDirectoryPicker", pick);
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: { ...SPACES, ...folder(node(HOME, ""), []) },
  });
  const handle = mount(el, { ...ctx, signal: session.signal });
  cleanup.push(() => handle.unmount());
  await waitFor(() => {
    expect(
      ui.getByRole("button", { name: "New folder" }).hasAttribute("disabled"),
    ).toBe(false);
  });
  fireEvent.click(ui.getByRole("button", { name: "Upload" }));
  fireEvent.click(await ui.findByText("Preview Nextcloud folder"));
  const choose = await ui.findByRole("button", { name: "Choose folder" });
  // The list asks on its own whether it may say who sees its items.
  const asked = () =>
    ctx.calls.api.filter((call) => !call.includes("/authz/check"));
  const calls = asked();
  fireEvent.click(choose);
  return () => {
    expect(asked()).toEqual(calls);
  };
}

it("previews a synced folder locally", async () => {
  const hidden = file(" bad");
  const pick = vi.fn(() =>
    Promise.resolve(
      directory(
        "Holiday",
        file("Photo"),
        directory("Empty"),
        denied("Locked"),
        hidden,
        file("Straße"),
        file("STRASSE"),
      ),
    ),
  );
  const unchanged = await preview(pick);
  await ui.findByText("Holiday");
  expect(pick).toHaveBeenCalledWith({ mode: "read" });
  expect(ui.getByText("1 file · 2 folders · 3 bytes")).toBeTruthy();
  expect(ui.getByText(/Locked.*unreadable/)).toBeTruthy();
  expect(ui.getByText(/bad.*unsupported/)).toBeTruthy();
  expect(ui.getAllByText(/name conflict/)).toHaveLength(2);
  expect(hidden.getFile).not.toHaveBeenCalled();
  expect(await axeViolations(ui.getByRole("dialog"))).toEqual([]);
  fireEvent.click(ui.getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(ui.queryByText("Holiday")).toBeNull();
  });
  unchanged();
});

it("leaves the Nextcloud client's own files behind", async () => {
  // The desktop client keeps these beside a synced folder and never uploads
  // them. A running client keeps rewriting the journal.
  const client = [
    ".sync_f7f3e208455c.db",
    ".sync_f7f3e208455c.db-wal",
    ".sync_f7f3e208455c.db-shm",
    "._sync_f7f3e208455c.db",
    ".csync_journal.db",
    ".nextcloudsync.log",
    ".owncloudsync.log",
    ".sync_f7f3e208455c.db-journal",
    ".nextcloudsync.log.1",
    ".nextcloudpermissions.log",
  ].map(file);
  await preview(() =>
    Promise.resolve(
      directory("Holiday", ...client, file(".sync_notes.txt"), file("Photo")),
    ),
  );
  await ui.findByText("2 files · 1 folder · 6 bytes");
  expect(ui.getAllByText(/Nextcloud client file/)).toHaveLength(client.length);
  for (const entry of client) expect(entry.getFile).not.toHaveBeenCalled();
});

it("keeps the words of saved progress", async () => {
  const seen = await inspect(
    directory(
      "Holiday",
      file("Photo"),
      denied("Locked"),
      file(" bad"),
    ) as unknown as Directory,
    new AbortController().signal,
  );
  // A changed word would end every copy that a person has not finished.
  expect((JSON.parse(manifest(seen)) as unknown[])[2]).toEqual([
    " bad — unsupported name or depth",
    "Locked — unreadable folder",
  ]);
});

it("refuses partial root listings", async () => {
  const unchanged = await preview(() => Promise.resolve(denied("Private")));
  await ui.findByText(/Check folder access/);
  expect(document.body.textContent).not.toMatch(/Partial|private details/);
  expect(ui.getByRole("button", { name: "Choose folder" })).toBeTruthy();
  unchanged();
});

it("stops before the next read", async () => {
  const next = file("Second");
  const first = file("First");
  let finish!: (file: File) => void;
  const pending = new Promise<File>((resolve) => {
    finish = resolve;
  });
  first.getFile.mockReturnValue(pending);
  const unchanged = await preview(() =>
    Promise.resolve(directory("Trip", first, next)),
  );
  await waitFor(() => {
    expect(first.getFile).toHaveBeenCalled();
  });
  fireEvent.click(ui.getByRole("button", { name: "Stop" }));
  await waitFor(() => {
    expect(ui.queryByRole("dialog")).toBeNull();
  });
  finish(new File([], "First"));
  await pending;
  expect(next.getFile).not.toHaveBeenCalled();
  unchanged();
});

it("never treats a drop or paste on the preview as an upload", async () => {
  await preview(() => Promise.resolve(directory("Empty")));
  await ui.findByText("Empty");
  const files = vi.fn(() => [new File(["private"], "a.txt")]);
  const dialog = ui.getByRole("dialog");
  const data = {
    types: ["Files"],
    items: [],
    get files() {
      return files();
    },
  };
  expect(fireEvent.drop(dialog, { dataTransfer: data })).toBe(false);
  fireEvent.paste(dialog, { clipboardData: data });
  expect(files).not.toHaveBeenCalled();
  expect(
    fireEvent.keyDown(dialog, { ctrlKey: true, shiftKey: true, key: "n" }),
  ).toBe(true);
});

it("discards a picker result after the session ends", async () => {
  const session = new AbortController();
  const root = directory("Trip");
  const read = vi.spyOn(root, "values");
  let finish!: (value: unknown) => void;
  const pending = new Promise((resolve) => {
    finish = resolve;
  });
  const unchanged = await preview(() => pending, session);
  session.abort();
  finish(root);
  await pending;
  expect(read).not.toHaveBeenCalled();
  unchanged();
});
