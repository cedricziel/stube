import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import {
  FAMILY,
  HOME,
  SPACES,
  filesContext,
  fileId,
  node,
  folder,
  problem,
} from "./fixtures.ts";
import { axeViolations } from "./axe.ts";

let cleanup: (() => unknown) | undefined;
afterEach(async () => {
  await cleanup?.();
  document.body.replaceChildren();
});

async function details(failure?: "stale" | "lost" | "revoked" | "empty") {
  const file = node(fileId(32), "Budget.txt");
  const ctx = filesContext({
    api: { ...SPACES, ...folder(node(HOME, ""), [file]) },
  });
  const path = `/api/files/v1/files/${pathId(file.id)}/versions`;
  const writes: [string, string | null, string | null][] = [];
  let version = 1;
  let empty = failure === "empty";
  const fetch = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = (url, init) => {
    if (!url.startsWith(path)) return fetch(url, init);
    if (empty) {
      empty = false;
      return Promise.resolve(
        Response.json({ content_etag: '"1"', previous: null }),
      );
    }
    if (init?.method === "POST") {
      const headers = new Headers(init.headers);
      writes.push([
        url,
        headers.get("if-match"),
        headers.get("idempotency-key"),
      ]);
      version++;
      if (failure === "lost" && writes.length === 1)
        return Promise.reject(new TypeError("Connection lost"));
      if (failure === "revoked")
        return Promise.resolve(problem(404, "urn:stube:problem:not-found"));
      if (failure === "stale")
        return Promise.resolve(
          problem(412, "urn:stube:problem:precondition-failed"),
        );
    }
    return Promise.resolve(
      Response.json({
        content_etag: JSON.stringify(String(version + 1)),
        previous: { version, size: 2048, replaced_at: "2026-12-01T10:00:00Z" },
      }),
    );
  };
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(el, ctx);
  cleanup = () => handle.unmount();
  fireEvent.click(await screen.findByText("Budget.txt"));
  fireEvent.click(screen.getByRole("button", { name: "Details" }));
  await screen.findByText("Previous save");
  return { writes, path };
}

async function click(name: string) {
  fireEvent.click(await screen.findByRole("button", { name }));
}

it("owner_can_cancel_restore_and_undo", async () => {
  const { writes, path } = await details();
  await click("Restore previous save");
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("Anyone with access");
  expect(await axeViolations(dialog)).toEqual([]);
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(writes).toEqual([]);
  await click("Restore previous save");
  await click("Restore");
  await click("Undo restore");
  await click("Restore");
  await waitFor(() => {
    expect(writes).toHaveLength(2);
  });
  expect(writes[0]).toEqual([`${path}/1/restore`, '"2"', expect.any(String)]);
  expect(writes[1]).toEqual([`${path}/2/restore`, '"3"', expect.any(String)]);
  expect(writes[0]?.[2]).not.toBe(writes[1]?.[2]);
});

it("stale_restore_prompts_refresh", async () => {
  const { writes } = await details("stale");
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText(/file changed/i);
  await click("Refresh history");
  await click("Restore previous save");
  await click("Restore");
  expect(writes[1]?.[1]).toBe('"3"');
});

it("retries an uncertain restore with the same key and save", async () => {
  const { writes } = await details("lost");
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText(/could not confirm/i);
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText("Previous save restored.");
  expect(writes[1]).toEqual(writes[0]);
});

it("removes the previous save when access is revoked", async () => {
  await details("revoked");
  await click("Restore previous save");
  await click("Restore");
  await screen.findByText("History is no longer available.");
  expect(screen.queryByText("Restore previous save")).toBeNull();
  expect(screen.queryByText(/^Replaced /)).toBeNull();
});

it("checks for a first overwrite without reopening Details", async () => {
  await details("empty");
  await screen.findByText("No previous save yet.");
  await click("Refresh history");
  await screen.findByRole("button", { name: "Restore previous save" });
});

const ADA = "0190aa00-0000-7000-8000-000000000009";

/** An hour lies between two saves, so each is a sitting of its own. */
const hourly = (): object[] =>
  Array.from({ length: 30 }, (_, i) => ({
    version: 30 - i,
    size: 2048,
    replaced_at: "2026-12-02T10:00:00Z",
    ...(i < 29
      ? { saved_at: at(-60 * i), saved_by: i === 0 ? ADA : "gone" }
      : {}),
  }));
const at = (minutes: number): string =>
  new Date(Date.UTC(2026, 11, 2, 9) + minutes * 60_000).toISOString();

/** A shared folder's note with 30 earlier saves, served 25 to a page. */
async function noteDetails(
  failure?: "full" | "denied",
  saves = hourly(),
  current?: object,
  scope?: string,
) {
  const file = node(fileId(33), "List.md");
  const ctx = filesContext({
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), []),
      ...folder(node(FAMILY, "Family"), [file]),
      "GET /api/v1/household/members": {
        items: [
          {
            id: `stube:core:account:${ADA}`,
            display_name: "Ada",
            role: "member",
          },
        ],
        next_cursor: null,
      },
    },
  });
  const path = `/api/files/v1/files/${pathId(file.id)}/versions`;
  const writes: [string, string | null][] = [];
  const fetch = ctx.api.fetch.bind(ctx.api);
  ctx.api.fetch = (url, init) => {
    if (!url.startsWith(path)) return fetch(url, init);
    if (failure === "denied")
      return Promise.resolve(problem(404, "urn:stube:problem:not-found"));
    const from = Number(/cursor=(\d+)/.exec(url)?.[1] ?? 0);
    if (init?.method === "POST") {
      writes.push([url, new Headers(init.headers).get("if-match")]);
      if (failure === "full")
        return Promise.resolve(
          problem(
            507,
            "urn:stube:problem:insufficient-storage",
            "Full",
            scope ? { scope } : {},
          ),
        );
    }
    return Promise.resolve(
      Response.json({
        content_etag: '"31"',
        previous: saves[0],
        ...(current && { current }),
        items: saves.slice(from, from + 25),
        next_cursor: from + 25 < saves.length ? String(from + 25) : null,
        keeps_all: true,
      }),
    );
  };
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(el, ctx);
  cleanup = () => handle.unmount();
  fireEvent.click(await screen.findByText("Family"));
  fireEvent.click(await screen.findByText("List.md"));
  fireEvent.click(screen.getByRole("button", { name: "Details" }));
  return { writes, path };
}

const rows = () =>
  [...screen.getByRole("list", { name: "Versions" }).children] as HTMLElement[];

const restoreRow = (index: number) =>
  fireEvent.click(
    within(rows().at(index) ?? document.body).getByRole("button"),
  );

it("lists every version of a note", async () => {
  await noteDetails();
  await screen.findByText("All versions are kept and use storage.");
  // The last one waits: the next page could belong to the same sitting.
  expect(rows()).toHaveLength(24);
  await waitFor(() => {
    expect(rows()[0]?.textContent).toMatch(/Saved .+ by Ada · 2 kB/);
  });
  expect(rows()[1]?.textContent).toMatch(/by someone who left/);
  await click("Show more versions");
  await waitFor(() => {
    expect(rows()).toHaveLength(30);
  });
  expect(rows()[29]?.textContent).toMatch(/^\s*Replaced /);
  expect(
    screen.queryByRole("button", { name: "Show more versions" }),
  ).toBeNull();
  expect(
    await axeViolations(screen.getByRole("list", { name: "Versions" })),
  ).toEqual([]);
});

it("restores a chosen version", async () => {
  const { writes, path } = await noteDetails();
  await screen.findByRole("list", { name: "Versions" });
  restoreRow(2);
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("anyone with access");
  fireEvent.click(within(dialog).getByRole("button", { name: "Restore" }));
  await screen.findByText("Version restored.");
  expect(writes).toEqual([[`${path}/28/restore`, '"31"']]);
});

it("says when storage is too full to restore a version", async () => {
  await noteDetails("full");
  await screen.findByRole("list", { name: "Versions" });
  restoreRow(1);
  await click("Restore");
  await screen.findByText("Storage is full. Nothing was changed.");
});

it.each([
  [
    "account",
    "Your storage is full. Delete files for good or ask a household admin for more space.",
  ],
  [
    "household",
    "This household's storage is full. Ask a household admin for more space.",
  ],
  ["instance", "The server is out of space. Ask whoever runs it to make room."],
])("says which storage is full: %s", async (scope, why) => {
  await noteDetails("full", hourly(), undefined, scope);
  await screen.findByRole("list", { name: "Versions" });
  restoreRow(1);
  await click("Restore");
  await screen.findByText(`${why} Nothing was changed.`);
});

it("shows no versions to someone who may not see them", async () => {
  await noteDetails("denied");
  await screen.findByRole("complementary");
  await waitFor(() => {
    expect(screen.queryByText("Versions")).toBeNull();
  });
});

/** `count` saves of `who` that end at `end`, `apart` minutes from each other. */
const sitting = (
  newest: number,
  count: number,
  who: string,
  end: number,
  apart = 1,
): object[] =>
  Array.from({ length: count }, (_, i) => ({
    version: newest - i,
    size: 2048,
    replaced_at: at(end - apart * i + apart),
    saved_at: at(end - apart * i),
    saved_by: who,
  }));

it("the_saves_of_one_sitting_are_one_line", async () => {
  const { writes, path } = await noteDetails(undefined, [
    ...sitting(9, 5, ADA, 0, 5),
    ...sitting(4, 1, "gone", -22),
    ...sitting(3, 3, ADA, -25, 29),
  ]);
  await screen.findByRole("list", { name: "Versions" });
  await waitFor(() => {
    expect(rows().map((row) => row.textContent.replace(/\s+/g, " "))).toEqual([
      expect.stringMatching(/8:40.+9:00.*, Ada · 5 saves Show/),
      expect.stringMatching(/Saved .*8:38.* by someone who left/),
      expect.stringMatching(/7:37.+8:35.*, Ada · 3 saves Show/),
    ]);
  });
  const [first] = rows();
  const open = within(first ?? document.body).getByRole("button", {
    name: /5 saves/,
  });
  expect(open.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(open);
  const single = [
    ...within(first ?? document.body).getByRole("list").children,
  ] as HTMLElement[];
  // The saves, and the text from before the sitting.
  expect(single).toHaveLength(6);
  expect(single[5]?.textContent).toMatch(/Before this: Saved .*8:38/);
  expect(
    await axeViolations(screen.getByRole("list", { name: "Versions" })),
  ).toEqual([]);
  fireEvent.click(
    within(single[5] ?? document.body).getByRole("button", { name: /^Show/ }),
  );
  await click("Restore");
  await screen.findByText("Version restored.");
  expect(writes).toEqual([[`${path}/4/restore`, '"31"']]);
});

it("a_line_restores_the_last_text_of_its_sitting", async () => {
  const { writes, path } = await noteDetails(undefined, [
    ...sitting(9, 5, "gone", 0),
    ...sitting(4, 3, ADA, -10),
  ]);
  const button = await screen.findByRole("button", {
    name: /^Show: .*Ada/,
  });
  fireEvent.click(button);
  await click("Restore");
  await screen.findByText("Version restored.");
  expect(writes).toEqual([[`${path}/4/restore`, '"31"']]);
});

it("the_present_text_belongs_to_its_sitting", async () => {
  await noteDetails(undefined, sitting(3, 2, ADA, 0), {
    size: 2048,
    saved_at: at(5),
    saved_by: ADA,
  });
  await screen.findByRole("list", { name: "Versions" });
  await waitFor(() => {
    expect(rows()[0]?.textContent).toMatch(
      /8:59.+9:05.*Ada · 3 saves\s+Current/,
    );
  });
  expect(rows()).toHaveLength(1);
  // It is what the note says, so there is nothing to restore.
  expect(screen.queryByRole("button", { name: /^Restore/ })).toBeNull();
});

it("a_sitting_across_pages_is_never_shown_in_part", async () => {
  await noteDetails(undefined, [
    ...sitting(100, 60, ADA, 0),
    ...sitting(40, 20, "gone", -300),
    ...sitting(20, 20, ADA, -600),
  ]);
  await screen.findByRole("list", { name: "Versions" });
  await waitFor(() => {
    expect(rows()).toHaveLength(1);
    expect(rows()[0]?.textContent).toMatch(/8:01.+9:00.*, Ada · 60 saves/);
  });
  await click("Show more versions");
  await waitFor(() => {
    expect(rows()).toHaveLength(3);
  });
  expect(rows()[1]?.textContent).toMatch(/· 20 saves/);
  expect(rows()[2]?.textContent).toMatch(/· 20 saves/);
  expect(
    screen.queryByRole("button", { name: "Show more versions" }),
  ).toBeNull();
});

it("a_sitting_that_does_not_end_says_only_what_is_known", async () => {
  await noteDetails(undefined, sitting(400, 400, ADA, 0));
  await screen.findByRole("list", { name: "Versions" });
  await waitFor(() => {
    expect(rows()[0]?.textContent).toMatch(/Until .*9:00.*, Ada/);
  });
  expect(rows()[0]?.textContent).not.toContain("saves");
});
