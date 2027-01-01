import { fireEvent, screen, within } from "@testing-library/dom";
import { afterEach, beforeAll, expect, it } from "vitest";
import type { FileNode, ScanReading } from "../src/api.ts";
import { mount } from "./mount.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
} from "./fixtures.ts";

const cleanup: (() => unknown)[] = [];
// The first page and the first look of axe cost a multiple of the next ones, so they come before the tests.
beforeAll(async () => {
  await axeViolations(await details({}));
  await clear();
}, 60_000);
afterEach(clear);
async function clear(): Promise<void> {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
}

async function details(extra: Partial<FileNode>): Promise<HTMLElement> {
  const file = node(fileId(7), "Brief.pdf", {
    media_type: "application/pdf",
    ...extra,
  });
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(
    el,
    filesContext({ api: { ...SPACES, ...folder(node(HOME, ""), [file]) } }),
  );
  cleanup.push(() => handle.unmount());
  fireEvent.click(await screen.findByText("Brief.pdf"));
  fireEvent.click(screen.getByRole("button", { name: "Details" }));
  const pane = await screen.findByRole("complementary", { name: "Details" });
  await within(pane).findByText("Kind");
  return pane;
}

it.each<[ScanReading, string]>([
  ["waiting", "Waiting to be read"],
  ["read", "Read. Search finds its words"],
  ["partial", "Partly read. Search finds the words of some pages"],
  ["no-words", "No words found"],
  ["failed", "Could not be read. Search finds it by name"],
  ["off", "Not read. Reading scans is off"],
])("Details says that a scan is %s", async (scan_text, sentence) => {
  const pane = await details({ scan_text });

  const term = within(pane).getByText("Scan");
  expect(term.nextElementSibling?.textContent).toBe(sentence);
  expect(await axeViolations(pane)).toEqual([]);
});

it("Details says nothing about a file that is not a scan", async () => {
  const pane = await details({});

  expect(within(pane).queryByText("Scan")).toBeNull();
});

it("Details leaves out a status it does not know", async () => {
  const pane = await details({ scan_text: "newer" as ScanReading });

  expect(within(pane).queryByText("Scan")).toBeNull();
});
