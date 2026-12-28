import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { libraryImport } from "../src/library-imports.ts";
import { receiptCsv, tally } from "../src/library-receipt.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { json, libraryServer, picked } from "./library-server.ts";

beforeAll(polyfillDialog);

const mounted: (() => void)[] = [];
afterEach(() => {
  libraryImport.reset();
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const ENTRY = "Import an exported library";

function open(change: (context: ModuleContext) => ModuleContext = (c) => c) {
  const server = libraryServer();
  server.state.on = (call) =>
    call.route === "GET /api/photos/v1/timeline/buckets"
      ? Response.json({ buckets: [] })
      : call.route.includes("phone-backups")
        ? Response.json({ items: [] })
        : null;
  const base = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  const element = document.createElement("div");
  document.body.append(element);
  const handle = mount(
    element,
    change({
      ...base,
      api: {
        ...base.api,
        fetch: (path: string, init?: RequestInit) => server.api.fetch(path, init),
      },
    }),
  );
  mounted.push(() => void handle.unmount());
  return { server, base };
}

async function choose(files: File[]): Promise<void> {
  await fireEvent.click(await screen.findByRole("button", { name: ENTRY }));
  const input = await screen.findByLabelText("Export folder");
  await fireEvent.change(input, { target: { files } });
}

const files = [
  picked("Export/Holiday/metadata.json", JSON.stringify({ title: "Holiday" })),
  picked("Export/Holiday/a.jpg", "A"),
  picked("Export/Holiday/a.jpg.json", json()),
  picked("Export/Holiday/b.jpg", "B"),
];

describe("Import an exported library", () => {
  it("nothing_is_stored_before_the_person_confirms", async () => {
    const { server } = open();
    await choose(files);
    const confirm = await screen.findByRole("button", {
      name: /^Import 2 items/,
    });
    expect(screen.getByText(/Only you can see the imported photos/)).toBeTruthy();
    expect(screen.getByText("Needs attention (1)")).toBeTruthy();
    expect(server.nodes).toEqual([]);
    await fireEvent.click(confirm);
    await screen.findByText(/The receipt accounts for all 4 files/);
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg"]);
    expect(server.albums[0]?.items.size).toBe(2);
  });

  it("a_reason_is_shown_and_continue_goes_on", async () => {
    const { server } = open();
    await choose(files);
    server.state.shared.add(server.state.home);
    await fireEvent.click(await screen.findByRole("button", { name: /^Import 2 items/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("Other people can see");
    server.state.shared.clear();
    await fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await screen.findByText(/Everything is done/);
  });

  it("hub_and_people_without_a_home_get_no_way_in", async () => {
    open(
      (c) =>
        ({
          ...c,
          objects: { ...c.objects, save: () => Promise.resolve() },
        }) as unknown as ModuleContext,
    );
    await screen.findByRole("button", { name: "Upload" });
    expect(screen.queryByRole("button", { name: ENTRY })).toBeNull();
    mounted.splice(0).forEach((cleanup) => {
      cleanup();
    });
    const { server } = open();
    const before = server.state.on;
    server.state.on = (call) =>
      call.route === "GET /api/files/v1/spaces" ? Response.json({ items: [] }) : before(call);
    await waitFor(() => {
      expect(server.state.calls.some((c) => c.route === "GET /api/files/v1/spaces")).toBe(true);
    });
    expect(screen.queryByRole("button", { name: ENTRY })).toBeNull();
  });
});

describe("receipt", () => {
  const lines = [
    { path: '=HYPERLINK("x")', result: "Imported", note: "" },
    { path: "a,b.jpg", result: "Imported", note: "Late" },
    { path: "c.html", result: "Left out", note: "" },
  ];
  it("no_name_runs_as_a_formula", () => {
    expect(receiptCsv(lines).split("\r\n").slice(1)).toEqual([
      `"'=HYPERLINK(""x"")","Imported",""`,
      '"a,b.jpg","Imported","Late"',
      '"c.html","Left out",""',
      "",
    ]);
  });
  it("counts_each_result", () => {
    expect(tally([...lines].reverse())).toEqual([
      { label: "Imported", value: 2 },
      { label: "Left out", value: 1 },
    ]);
  });
});
