import { BlobReader, BlobWriter, ZipWriter } from "@zip.js/zip.js/index-native.js";
import { page, userEvent } from "vitest/browser";
import { expect, it, vi } from "vitest";
import { mount } from "../../src/index.ts";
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
    const warning = page.getByText(/leaves some names out without listing them/);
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
    const input = el.querySelector<HTMLInputElement>('input[accept="application/zip"]');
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
