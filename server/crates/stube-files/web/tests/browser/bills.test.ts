import { userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { fireEvent, screen } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import {
  Encrypter,
  generateIdentity,
  identityToRecipient,
} from "age-encryption";
import { mount } from "../../src/index.ts";
import { pathId } from "../../src/api.ts";
import {
  HOME,
  childrenPath,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "../../test/fixtures.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

const content = (n: number) =>
  `GET /api/files/v1/files/${pathId(fileId(n))}/content`;
const bytes = new Uint8Array([255, 216, 255, 1, 2, 3]);

async function search(
  {
    denied = false,
    wrongKey = false,
    phrase = "SERVICE charge",
    denyNext = false,
  } = {},
  save?: () => Promise<{ saved: boolean }>,
) {
  const identity = await generateIdentity();
  const encrypt = new Encrypter();
  encrypt.addRecipient(await identityToRecipient(identity));
  const text = await encrypt.encrypt(
    "Supplier: Grid Co\n\nMeter service\ncharge\n",
  );
  const photo = await encrypt.encrypt(bytes);
  const bill = node(folderId(2), "Bill-" + "a".repeat(32));
  const transcript = vi.fn(() => new Response(new Uint8Array(text)));
  const original = vi.fn(() =>
    denied
      ? problem(404, "urn:stube:problem:not-found")
      : new Response(new Uint8Array(photo)),
  );
  const ctx = filesContext({
    ...(save ? { save } : {}),
    api: {
      ...SPACES,
      ...folder(
        node(HOME, ""),
        denyNext ? [bill, node(folderId(3), "Bill-" + "b".repeat(32))] : [bill],
      ),
      [childrenPath(folderId(3))]: () =>
        problem(403, "urn:stube:problem:forbidden"),
      ...folder(bill, [
        node(fileId(1), "bill.txt.age"),
        node(fileId(2), "original.jpg.age"),
      ]),
      [content(1)]: transcript,
      [content(2)]: original,
    },
  });
  const el = document.createElement("div");
  document.body.append(el);
  const app = mount(el, ctx);
  cleanup.push(() => app.unmount());
  (await screen.findByRole("button", { name: "Upload" })).click();
  (await screen.findByText("Private bills")).click();
  const input = await screen.findByLabelText("Bill key");
  const transfer = new DataTransfer();
  transfer.items.add(new File(["private"], "key.age"));
  const ordinaryDrop = vi.fn();
  el.querySelector(".files")?.addEventListener("drop", ordinaryDrop);
  const drop = new DragEvent("drop", {
    bubbles: true,
    cancelable: true,
    dataTransfer: transfer,
  });
  input.dispatchEvent(drop);
  expect(drop.defaultPrevented).toBe(true);
  expect(ordinaryDrop).not.toHaveBeenCalled();
  const key = wrongKey ? await generateIdentity() : identity;
  await userEvent.upload(
    await screen.findByLabelText("Bill key"),
    new File(["# key\n" + key + "\n"], "bill.key"),
  );
  fireEvent.input(screen.getByLabelText("Printed phrase"), {
    target: { value: phrase },
  });
  expect(transcript).not.toHaveBeenCalled();
  (await screen.findByRole("button", { name: "Find on this device" })).click();
  await vi.waitFor(() => {
    expect(transcript).toHaveBeenCalledOnce();
  });
  expect(original).not.toHaveBeenCalled();
  return original;
}

it("finds a printed phrase locally and exports the original", async () => {
  const read = await search();
  const blob = vi.spyOn(URL, "createObjectURL");
  const click = vi
    .spyOn(HTMLAnchorElement.prototype, "click")
    .mockImplementation(() => undefined);
  (
    await screen.findByRole("button", { name: "Export original for Grid Co" })
  ).click();
  await vi.waitFor(() => {
    expect(click).toHaveBeenCalledOnce();
  });
  expect(read).toHaveBeenCalledOnce();
  const saved = blob.mock.calls[0]?.[0];
  if (!(saved instanceof Blob)) throw new Error("Missing export");
  expect(new Uint8Array(await saved.arrayBuffer())).toEqual(bytes);
});

it("clears matches when export is denied", async () => {
  await search({ denied: true });
  const click = vi
    .spyOn(HTMLAnchorElement.prototype, "click")
    .mockImplementation(() => undefined);
  (
    await screen.findByRole("button", { name: "Export original for Grid Co" })
  ).click();
  await screen.findByRole("alert");
  expect(document.body.textContent).not.toContain("Grid Co");
  expect(click).not.toHaveBeenCalled();
});

it("keeps a Home viewer with another key from seeing the supplier", async () => {
  await search({ wrongKey: true });
  await screen.findByText(/Search incomplete/);
  expect(document.body.textContent).not.toContain("Grid Co");
});

it("excludes the generated supplier header from printed phrases", async () => {
  await search({ phrase: "supplier" });
  await screen.findByText("No matches in readable bills.");
});

it("discards earlier matches when the next folder is denied", async () => {
  await search({ denyNext: true });
  await screen.findByRole("alert");
  expect(document.body.textContent).not.toContain("Grid Co");
});

it("passes only the encrypted original ID to Hub", async () => {
  const save = vi
    .fn()
    .mockResolvedValueOnce({ saved: true })
    .mockResolvedValueOnce({ saved: false })
    .mockRejectedValueOnce(new Error("Revoked"));
  const original = await search({}, save);
  const action = await screen.findByRole("button", {
    name: "Save encrypted original for Grid Co",
  });
  action.click();
  await screen.findByText("Encrypted original saved.");
  action.click();
  await screen.findByText("Save cancelled.");
  expect(save.mock.calls).toEqual([[fileId(2)], [fileId(2)]]);
  action.click();
  await screen.findByRole("alert");
  expect(document.body.textContent).not.toContain("Grid Co");
  expect(original).not.toHaveBeenCalled();
});

it("requires confirmation and reselection of a generated key", async () => {
  const el = document.createElement("div");
  document.body.append(el);
  const app = mount(
    el,
    filesContext({ api: { ...SPACES, ...folder(node(HOME, ""), []) } }),
  );
  cleanup.push(() => app.unmount());
  (await screen.findByRole("button", { name: "Upload" })).click();
  (await screen.findByText("Private bills")).click();
  const blob = vi.spyOn(URL, "createObjectURL");
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(
    () => undefined,
  );
  (await screen.findByRole("button", { name: "Create a bill key" })).click();
  expect(blob).not.toHaveBeenCalled();
  (
    await screen.findByRole("button", { name: "Download new private key" })
  ).click();
  await vi.waitFor(() => {
    expect(blob).toHaveBeenCalledOnce();
  });
  const file = blob.mock.calls[0]?.[0];
  if (!(file instanceof Blob)) throw new Error("Missing key");
  const key = (await file.text()).trim();
  expect(await identityToRecipient(key)).toMatch(/^age1/u);
  expect(
    screen.getByRole<HTMLButtonElement>("button", { name: "Import scan" })
      .disabled,
  ).toBe(true);
});
