import { userEvent } from "vitest/browser";
import { fireEvent, screen } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import { Decrypter, generateIdentity } from "age-encryption";
import { mount } from "../../test/mount.ts";
import { pathId } from "../../src/api.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  node,
  problem,
} from "../../test/fixtures.ts";
import { fakeServer } from "../../test/upload-server.ts";
// Loaded here, not while a test waits for it.
import "../../src/Bills.svelte";
import "../../src/NoteEditor.svelte";
import "../../src/write/Writer.svelte";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

async function selectPhoto(shared = false) {
  const key = await generateIdentity();
  const server = fakeServer();
  const home = node(HOME, "");
  const ctx = filesContext({
    api: {
      ...SPACES,
      ...folder(home, []),
      [`GET /api/files/v1/nodes/${pathId(HOME)}?private_home_only=true`]: () =>
        shared
          ? problem(403, "urn:stube:problem:forbidden")
          : Response.json(home, { headers: { "Stube-Private-Home": "true" } }),
    },
  });
  const el = document.createElement("div");
  document.body.append(el);
  const api = {
    ...ctx.api,
    fetch: ((path, init) =>
      init?.method === "POST" || init?.method === "PATCH"
        ? server.api.fetch(path, init)
        : ctx.api.fetch(path, init)) satisfies typeof ctx.api.fetch,
  };
  const app = mount(el, { ...ctx, api });
  cleanup.push(() => app.unmount());
  (await screen.findByRole("button", { name: "More" })).click();
  (await screen.findByText("Private bills")).click();
  await userEvent.upload(
    await screen.findByLabelText("Bill key"),
    new File([key], "private.key"),
  );
  (await screen.findByRole("button", { name: "Import scan" })).click();
  const input = await screen.findByLabelText("Bill photo");
  const transfer = new DataTransfer();
  transfer.items.add(new File(["private"], "scan.png"));
  const drop = new DragEvent("drop", {
    bubbles: true,
    cancelable: true,
    dataTransfer: transfer,
  });
  input.dispatchEvent(drop);
  expect(drop.defaultPrevented).toBe(true);
  const canvas = document.createElement("canvas");
  canvas.width = 800;
  canvas.height = 250;
  const pen = canvas.getContext("2d");
  if (!pen) throw new Error("Missing canvas");
  pen.fillStyle = "white";
  pen.fillRect(0, 0, 800, 250);
  pen.fillStyle = "black";
  pen.font = "48px sans-serif";
  pen.fillText("Meter service charge", 50, 120);
  const photo = await (await fetch(canvas.toDataURL())).blob();
  await userEvent.upload(
    await screen.findByLabelText("Bill photo"),
    new File([photo], "private.png", { type: "image/png" }),
  );
  return { server, key, photo };
}

it("recognizes a printed charge only on request", async () => {
  const { server } = await selectPhoto();
  const text = screen.getByLabelText<HTMLTextAreaElement>("Recognized text");
  expect(text.value).toBe("");
  (
    await screen.findByRole("button", { name: "Recognize on this device" })
  ).click();
  await vi.waitFor(
    () => {
      expect(text.value).toContain("Meter service charge");
    },
    { timeout: 20000 },
  );
  expect(server.log).toEqual([]);
}, 30000);

async function review(shared = false) {
  const { server, key, photo } = await selectPhoto(shared);
  fireEvent.input(screen.getByLabelText("Recognized text"), {
    target: { value: "Gr1d Co\nMeter service charge" },
  });
  (
    await screen.findByRole("button", { name: "Review on this device" })
  ).click();
  const supplier = await screen.findByLabelText<HTMLInputElement>("Supplier");
  expect(supplier.value).toBe("Gr1d Co");
  fireEvent.input(supplier, { target: { value: "Grid Co" } });
  expect(server.log).toEqual([]);
  (
    await screen.findByRole("button", {
      name: "Confirm and save encrypted bill",
    })
  ).click();
  return { server, key, photo };
}

it("files only the encrypted photo and confirmed transcript", async () => {
  const { server, key, photo } = await review();
  await screen.findByText(/Saved in Home\/Bill-/);
  expect(server.folders[0]?.name).toMatch(/^Bill-[a-f0-9]{32}$/u);
  expect(server.folders).toMatchObject([
    {
      parent: HOME,
      private_home_only: true,
    },
  ]);
  expect(server.files).toMatchObject(
    ["original.png.age", "bill.txt.age"].map((name) => ({
      name,
      parent: server.folders[0]?.id,
      on_conflict: "fail",
      private_home_only: true,
    })),
  );
  const reader = new Decrypter();
  reader.addIdentity(key);
  const [image, text] = [...server.uploads.values()].map(
    (item) => item.bytes[0],
  );
  if (!image || !text) throw new Error("Missing upload");
  expect(await reader.decrypt(image)).toEqual(
    new Uint8Array(await photo.arrayBuffer()),
  );
  expect(await reader.decrypt(text, "text")).toBe(
    "Supplier: Grid Co\n\nGr1d Co\nMeter service charge\n",
  );
});

it("does not upload when Home is shared", async () => {
  const { server } = await review(true);
  await screen.findByRole("alert");
  expect(server.log).toEqual([]);
});
