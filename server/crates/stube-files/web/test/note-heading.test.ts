import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { pathId } from "../src/api.ts";
import { mount } from "./mount.ts";
import { SPACES, fileId, filesContext, node, nodePath } from "./fixtures.ts";
import { parseInPage } from "./parse-in-page.ts";

const NOTE = fileId(80);
const PART = "../src/note-heading.ts";
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.doUnmock(PART);
  document.body.replaceChildren();
});

/** A note in Files with a link to a heading of its own. */
async function open() {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${NOTE}`,
    api: {
      ...SPACES,
      [nodePath(NOTE)]: node(NOTE, "Start.md"),
      [`GET /api/files/v1/files/${pathId(NOTE)}/content?disposition=inline`]:
        () =>
          new Response("[[#To pack]]\n\n## To pack\n\nSocks", {
            headers: { etag: '"1"' },
          }),
      "POST /api/v1/authz/check": { allowed: false },
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const ui = within(el);
  return {
    link: await ui.findByRole("link", { name: "To pack" }),
    heading: ui.getByRole("heading", { name: "To pack" }),
    calls: ctx.calls,
  };
}

it("a_link_to_a_heading_jumps_once_its_part_is_loaded", async () => {
  let arrive: () => void = () => undefined;
  const slow = new Promise<void>((resolve) => (arrive = resolve));
  vi.doMock(PART, async (original) => {
    await slow;
    return original();
  });
  const { link, heading } = await open();
  fireEvent.click(link);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(document.activeElement).not.toBe(heading);
  arrive();
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
});

it("a_link_to_a_heading_says_when_its_part_does_not_load_and_works_again", async () => {
  vi.doMock(PART, () => {
    throw new Error("offline");
  });
  const { link, heading, calls } = await open();
  fireEvent.click(link);
  await waitFor(() => {
    expect(calls.toast.at(-1)?.message).toBe("Files could not be loaded");
  });
  vi.doUnmock(PART);
  fireEvent.click(link);
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  expect(calls.toast).toHaveLength(1);
});
