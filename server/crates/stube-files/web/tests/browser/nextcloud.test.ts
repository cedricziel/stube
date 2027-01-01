import {
  BlobReader,
  BlobWriter,
  ZipWriter,
} from "@zip.js/zip.js/index-native.js";
import { page, userEvent } from "vitest/browser";
import { expect, it, vi } from "vitest";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  node,
} from "../../test/fixtures.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

it("inspects a real directory and leaves its contents intact", async () => {
  const parent = await navigator.storage.getDirectory();
  const root = await parent.getDirectoryHandle(crypto.randomUUID(), {
    create: true,
  });
  await root.getDirectoryHandle("Empty", { create: true });
  const photo = await root.getFileHandle("Photo.jpg", { create: true });
  const writer = await photo.createWritable();
  await writer.write("abc");
  await writer.close();
  vi.stubGlobal("showDirectoryPicker", vi.fn().mockResolvedValue(root));
  const el = document.createElement("div");
  document.body.append(el);
  const app = mount(
    el,
    filesContext({
      route: `/folder/${HOME}`,
      api: { ...SPACES, ...folder(node(HOME, ""), []) },
    }),
  );
  try {
    const button = (name: string) =>
      page.getByRole("button", { name, exact: true });
    await button("More").click();
    await page.getByText("Preview Nextcloud folder").click();
    await button("Choose folder").click();
    await expect
      .element(page.getByText("1 file · 2 folders · 3 bytes"))
      .toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
    expect(await (await photo.getFile()).text()).toBe("abc");
  } finally {
    await app.unmount();
    vi.unstubAllGlobals();
    el.remove();
    await parent.removeEntry(root.name, { recursive: true });
  }
});

it("says a folder can hide names and offers the ZIP that keeps them", async () => {
  const parent = await navigator.storage.getDirectory();
  const root = await parent.getDirectoryHandle(crypto.randomUUID(), {
    create: true,
  });
  vi.stubGlobal("showDirectoryPicker", vi.fn().mockResolvedValue(root));
  const el = document.createElement("div");
  document.body.append(el);
  const app = mount(
    el,
    filesContext({
      route: `/folder/${HOME}`,
      api: { ...SPACES, ...folder(node(HOME, ""), []) },
    }),
  );
  try {
    const button = (name: string) =>
      page.getByRole("button", { name, exact: true });
    const open = async () => {
      await button("More").click();
      await page.getByText("Preview Nextcloud folder").click();
    };
    const warning = page.getByText(
      /leaves some names out without listing them/,
    );
    await open();
    await button("Choose folder").click();
    await expect.element(warning).toBeVisible();
    await button("Close").click();
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();

    await open();
    await expect.element(button("Choose ZIP")).toBeVisible();
    const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
    // A name Chromium never lists from a picked folder.
    await zip.add("Holiday/desktop.ini", new BlobReader(new Blob(["abc"])));
    const input = el.querySelector<HTMLInputElement>(
      'input[accept="application/zip"]',
    );
    if (!input) throw new Error("No ZIP input");
    await userEvent.upload(input, new File([await zip.close()], "Holiday.zip"));
    await expect
      .element(page.getByText("1 file · 1 folder · 3 bytes"))
      .toBeVisible();
    await expect.element(warning).not.toBeInTheDocument();
  } finally {
    await app.unmount();
    vi.unstubAllGlobals();
    el.remove();
    await parent.removeEntry(root.name, { recursive: true });
  }
});

async function archive(
  names: string[],
  options: { password?: string; symlink?: boolean } = {},
) {
  const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
  for (const name of names)
    await zip.add(
      name,
      new BlobReader(new Blob([name.endsWith("/") ? "" : "abc"])),
      {
        directory: name.endsWith("/"),
        ...(options.password ? { password: options.password } : {}),
        ...(options.symlink ? { unixMode: 0o120777 } : {}),
      },
    );
  return new File([await zip.close()], "Holiday.zip", {
    type: "application/zip",
  });
}

const REFUSALS = [
  {
    cause: "a ZIP over 64 MiB",
    source: async () => {
      const file = await archive(["Holiday/a.txt"]);
      Object.defineProperty(file, "size", { value: 64 * 1024 * 1024 + 1 });
      return file;
    },
    says: "This ZIP is too large. The ZIP and its unpacked contents must each be 64 MiB or smaller. Choose a smaller folder and download it as a ZIP.",
  },
  {
    cause: "too many items",
    source: () =>
      archive(
        Array.from(
          { length: 40 },
          (_, i) => "Holiday/" + String(i) + "/" + "sub/".repeat(25) + "one",
        ),
      ),
    says: "This ZIP has more than 1,000 items including folders. Choose a smaller folder and download it as a ZIP.",
  },
  {
    cause: "encryption",
    source: () => archive(["Holiday/a.txt"], { password: "secret" }),
    says: "This ZIP contains encrypted entries. Make an unencrypted ZIP of one folder and try again.",
  },
  {
    cause: "an unsafe path",
    source: () => archive(["Holiday/../escape"]),
    says: "This ZIP contains an unsafe entry or path, such as a link, a backslash or “..”. Make a new ZIP of one folder and try again.",
  },
  {
    cause: "duplicate or conflicting names",
    source: () => archive(["Holiday/file", "Holiday/file/nested"]),
    says: "This ZIP has duplicate names or both a file and a folder with the same name. Make a new ZIP of one folder and try again.",
  },
  {
    cause: "a symlink",
    source: () => archive(["Holiday/link"], { symlink: true }),
    says: "This ZIP contains an unsafe entry or path, such as a link, a backslash or “..”. Make a new ZIP of one folder and try again.",
  },
  {
    cause: "the wrong folder structure",
    source: () => archive(["Holiday/a.txt", "Other/b.txt"]),
    says: "This ZIP must contain one top-level folder. Download that folder as a ZIP and try again.",
  },
  {
    cause: "corrupt bytes",
    source: () =>
      Promise.resolve(
        new File([new Uint8Array([1, 2, 3, 4])], "Broken.zip", {
          type: "application/zip",
        }),
      ),
    says: "Couldn’t read this ZIP. Check that it is complete and try a new ZIP of one folder.",
  },
] as const;

it("says why a ZIP is refused and writes nothing", async () => {
  vi.stubGlobal("showDirectoryPicker", undefined);
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: { ...SPACES, ...folder(node(HOME, ""), []) },
  });
  const app = mount(el, ctx);
  try {
    const button = (name: string) =>
      page.getByRole("button", { name, exact: true });
    await button("More").click();
    await page.getByText("Preview Nextcloud folder").click();
    await expect.element(button("Choose ZIP")).toBeVisible();
    const input = el.querySelector<HTMLInputElement>(
      'input[accept="application/zip"]',
    );
    if (!input) throw new Error("No ZIP input");
    const writes = () =>
      ctx.calls.api.filter(
        (call) =>
          /^(POST|PUT|PATCH|DELETE) /.test(call) &&
          !call.startsWith("POST /api/v1/authz/check"),
      );
    for (const refusal of REFUSALS) {
      const before = writes().length;
      // Set files in place so the synthetic size override survives the change.
      Object.defineProperty(input, "files", {
        configurable: true,
        value: [await refusal.source()],
      });
      input.dispatchEvent(new Event("change", { bubbles: true }));
      await expect
        .element(page.getByRole("alert"))
        .toHaveTextContent(refusal.says);
      expect(writes(), refusal.cause).toHaveLength(before);
    }
  } finally {
    await app.unmount();
    vi.unstubAllGlobals();
    el.remove();
  }
});
