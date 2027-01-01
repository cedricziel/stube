import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { mount } from "../../test/mount.ts";
import {
  FAMILY,
  SPACES_PATH,
  fileId,
  filesContext,
  folder,
  node,
} from "../../test/fixtures.ts";

const ROOT = node(FAMILY, "");
const FILES = ["Beach.jpg", "Directions.md", "Tickets.pdf"].map((name, at) =>
  node(fileId(10 + at), name),
);

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

it("the_line_on_who_can_see_a_folder_leaves_the_rows_where_they_are", async () => {
  await page.viewport(820, 560);
  const box = document.createElement("div");
  box.style.cssText =
    "display: grid; grid-template-rows: minmax(0, 1fr); height: 100vh";
  const el = document.createElement("div");
  box.append(el);
  document.body.replaceChildren(box);
  document.body.style.margin = "0";
  let answer = (): void => undefined;
  const asked = new Promise<void>((resolve) => {
    answer = resolve;
  });
  const ctx = filesContext({
    route: `/folder/${FAMILY}`,
    api: {
      [SPACES_PATH]: {
        items: [
          {
            id: "sp_family",
            kind: "shared",
            name: "Family",
            root: FAMILY,
            state: "s1",
            audience: "everyone",
          },
        ],
      },
      ...folder(ROOT, FILES),
      "POST /api/v1/authz/check": async () => {
        await asked;
        return Response.json({ allowed: false });
      },
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const tops = () =>
    FILES.map(
      (file) =>
        el.querySelector(`[data-node="${file.id}"]`)?.getBoundingClientRect()
          .top,
    );
  await waitFor(() => {
    expect(tops()).not.toContain(undefined);
  });
  const before = tops();
  expect(el.querySelector("[data-shared-line]")).toBeNull();

  answer();

  const line = await waitFor(() => {
    const found = el.querySelector("[data-shared-line]");
    if (!found) throw new Error("no line");
    return found;
  });
  expect(tops()).toEqual(before);
  const { bottom, height } = line.getBoundingClientRect();
  expect(height).toBeGreaterThan(0);
  expect(bottom).toBeLessThanOrEqual(window.innerHeight);
});
