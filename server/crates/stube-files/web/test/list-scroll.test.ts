import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { mount } from "./mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const MANY = Array.from({ length: 200 }, (_, i) =>
  node(fileId(100 + i), `file-${String(i).padStart(3, "0")}.txt`),
);

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

it("draws_the_rows_it_is_scrolled_to", async () => {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: { ...SPACES, ...folder(ROOT, MANY) },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const list = await waitFor(() => {
    const found = el.querySelector<HTMLElement>("[role=listbox]");
    if (!found?.querySelector(`[data-node="${fileId(100)}"]`))
      throw new Error("no rows");
    return found;
  });
  const furthest = (): number =>
    Math.max(
      ...[...list.querySelectorAll("[role=option]")].map((row) =>
        Number(row.getAttribute("aria-posinset")),
      ),
    );
  expect(furthest()).toBeLessThan(20);

  // Far past the first screen.
  list.scrollTop = 5000;
  fireEvent.scroll(list);

  await waitFor(() => {
    expect(furthest()).toBeGreaterThan(100);
  });
});
