import { waitFor } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { albumPath } from "../../src/albums.ts";
import { mount } from "../../src/index.ts";
import { uploads } from "../../src/uploads.ts";
import { album, detailOf, json, open, pageOf } from "../albums-helpers.ts";
import { ROOT } from "../upload-fake.ts";
import { fakeServer } from "../upload-server.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const mounted: (() => void)[] = [];

afterEach(async () => {
  uploads.cancelHeld();
  await uploads.idle();
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

async function openAt(width: number, shared: string[] = []) {
  await page.viewport(width, 844);
  const server = fakeServer({ shared });
  server.answer.on = (call) =>
    call.route === "GET /api/photos/v1/timeline/buckets"
      ? Response.json({ buckets: [] })
      : null;
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (path, init) => server.api.fetch(path, init);
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(button("Upload")).toBeDefined();
  });
}

const button = (name: string): HTMLButtonElement | undefined =>
  [...document.querySelectorAll("button")].find(
    (b) => (b.ariaLabel ?? b.textContent.trim()) === name,
  );

const picker = (): HTMLInputElement => {
  const input = document.querySelector<HTMLInputElement>("input[type=file]");
  if (!input) throw new Error("no file input");
  return input;
};

const fits = (): void => {
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
    document.documentElement.clientWidth,
  );
  for (const b of document.querySelectorAll("button")) {
    const box = b.getBoundingClientRect();
    expect(box.right).toBeLessThanOrEqual(window.innerWidth + 0.5);
  }
};

const long = `${"a-very-long-file-name-".repeat(4)}.jpg`;

describe("Upload in a real browser", () => {
  it("keyboard_opens_the_file_picker", async () => {
    await openAt(1000);
    let opened = 0;
    picker().addEventListener("click", (event) => {
      event.preventDefault();
      opened += 1;
    });
    button("Upload")?.focus();
    expect(document.activeElement).toBe(button("Upload"));
    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard(" ");
    expect(opened).toBe(2);
  });

  it("panel_and_question_fit_a_phone", async () => {
    await openAt(390, [ROOT]);
    await userEvent.upload(
      picker(),
      new File(["abc"], long, { type: "image/jpeg" }),
    );
    await waitFor(() => {
      expect(button("Upload anyway")).toBeDefined();
    });
    fits();
    button("Upload anyway")?.click();
    await waitFor(() => {
      expect(document.body.textContent).toContain("1 of 1 uploaded");
    });
    fits();
  });

  it("add_dialog_keeps_its_buttons_on_a_phone", async () => {
    await page.viewport(390, 844);
    const audience = { everyone: false, accounts: [] };
    const shared = album(2, {
      title: "Lake",
      role: "contributor",
      shared: true,
    });
    const server = fakeServer();
    const opened = open(albumPath(shared.id), {
      albums: () => pageOf([shared]),
      detail: () =>
        json(detailOf(2, { title: "Lake", role: "contributor", audience })),
      other: (url, init) => {
        if (url.pathname === "/api/v1/household/members")
          return json({ items: [], next_cursor: null });
        return /^\/api\/(files|v1\/me\/households)/.test(url.pathname)
          ? server.api.fetch(url.pathname, init)
          : undefined;
      },
    });
    opened.element.style.height = "100vh";
    await waitFor(() => {
      expect(server.routes("GET /api/v1/me/households")).toHaveLength(1);
      expect(button("Add photos")).toBeDefined();
    });
    button("Add photos")?.click();
    await waitFor(() => {
      expect(button("Choose from your computer")).toBeDefined();
    });
    const files = Array.from(
      { length: 20 },
      (_, n) => new File(["a"], `${String(n)}-${long}`, { type: "image/jpeg" }),
    );
    await userEvent.upload(picker(), files);
    await waitFor(() => {
      expect(button("Upload and add 20")?.disabled).toBe(false);
    });
    fits();
    for (const name of ["Upload and add 20", "Cancel"])
      expect(button(name)?.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        window.innerHeight,
      );
  });
});
