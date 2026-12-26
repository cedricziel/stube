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
    await button("Upload").click();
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
