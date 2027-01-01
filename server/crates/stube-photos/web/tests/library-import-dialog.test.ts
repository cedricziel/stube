import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { blake3Hex } from "@stube/upload";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { LibraryImport } from "../src/library-import.ts";
import { libraryImport } from "../src/library-imports.ts";
import { receiptCsv, tally } from "../src/library-receipt.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { json, libraryServer, picked } from "./library-server.ts";
import { problem } from "./upload-fake.ts";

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
        fetch: (path: string, init?: RequestInit) =>
          server.api.fetch(path, init),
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
    expect(
      screen.getByText(/Only you can see the imported photos/),
    ).toBeTruthy();
    expect(screen.getByText("Needs attention (1)")).toBeTruthy();
    expect(server.nodes).toEqual([]);
    await fireEvent.click(confirm);
    await screen.findByText(
      /The receipt accounts for all 4 files in this selection/,
    );
    expect(server.created().sort()).toEqual(["a.jpg", "b.jpg"]);
    expect(server.albums[0]?.items.size).toBe(2);
  });

  it("a_reason_is_shown_and_continue_goes_on", async () => {
    const { server } = open();
    await choose(files);
    server.state.shared.add(server.state.home);
    await fireEvent.click(
      await screen.findByRole("button", { name: /^Import 2 items/ }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Other people can see",
    );
    server.state.shared.clear();
    await fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await screen.findByText(/Everything is done/);
  });

  const alerts = (): string =>
    screen
      .queryAllByRole("alert")
      .map((alert) => alert.textContent.replace(/\s+/g, " "))
      .join(" ");

  it("a_damaged_part_is_said_at_every_step", async () => {
    const { server } = open();
    const damaged = new File(["not a ZIP any more"], "part-2.zip");
    await choose([...files, damaged]);
    const confirm = await screen.findByRole("button", {
      name: /^Import 2 items/,
    });
    expect(alerts()).toContain("part-2.zip could not be read");
    await fireEvent.click(confirm);
    await screen.findByRole("button", { name: "Save receipt" });
    expect(alerts()).toContain("part-2.zip could not be read");
    expect(screen.queryByText(/Everything is done/)).toBeNull();
    expect(screen.queryByText(/accounts for all/)).toBeNull();

    // The rest is there now, without an album to fill.
    await fireEvent.click(
      screen.getByRole("button", { name: "Choose another export" }),
    );
    server.state.library.set(await blake3Hex(new Blob(["Z"])), "asset");
    await fireEvent.change(await screen.findByLabelText("Export folder"), {
      target: { files: [picked("z.jpg", "Z"), damaged] },
    });
    await waitFor(() => {
      expect(alerts()).toContain("part-2.zip could not be read");
    });
    expect(screen.queryByText(/already in Stube\.$/)).toBeNull();
  });

  it("an_unfinished_part_and_a_gap_are_said_at_every_step", async () => {
    const { server } = open();
    server.state.library.set(await blake3Hex(new Blob(["Z"])), "asset");
    await choose([
      picked("z.jpg", "Z"),
      new File(["x"], "Export-001.zip.crdownload"),
      new File(["x"], "Export-003.tgz"),
    ]);
    await waitFor(() => {
      expect(alerts()).toContain(
        "Export-001.zip.crdownload, Export-003.tgz could not be read",
      );
    });
    expect(alerts()).toContain("Export-002.zip is not in this selection");
    expect(screen.queryByText(/already in Stube\.$/)).toBeNull();
  });

  it("only_damaged_parts_are_not_called_empty", async () => {
    open();
    await choose([new File(["broken"], "part-1.zip")]);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "part-1.zip could not be read",
    );
  });

  it("a_file_that_is_not_imported_is_said_at_every_step", async () => {
    open();
    await choose([...files, picked("Export/Holiday/empty.jpg", "")]);
    const confirm = await screen.findByRole("button", {
      name: /^Import 2 items/,
    });
    expect(alerts()).toContain("1 file cannot be imported");
    await fireEvent.click(confirm);
    await screen.findByText(/The receipt accounts for all 5 files/);
    expect(alerts()).toContain("1 file was not imported");
    expect(screen.queryByText(/Everything is done/)).toBeNull();
  });

  it("details_without_their_picture_are_said", async () => {
    open();
    await choose([...files, picked("Export/Holiday/gone.jpg.json", json())]);
    await fireEvent.click(
      await screen.findByRole("button", { name: /^Import 2 items/ }),
    );
    await screen.findByText(/The receipt accounts for all 5 files/);
    expect(alerts()).toContain(
      "1 description in this selection certainly fits no picture",
    );
    expect(screen.queryByText(/Everything is done/)).toBeNull();
  });

  it.each([
    ["a stored picture", "z.jpg.json"],
    ["no picture", "metadata.json"],
  ])("a_description_that_cannot_be_read_is_said (%s)", async (_, name) => {
    const { server } = open();
    await server.put("Phone/z.jpg", "Z");
    await choose([picked("z.jpg", "Z"), picked(name, "{")]);
    await waitFor(() => {
      expect(alerts()).toContain(
        "1 description in this selection could not be read",
      );
    });
    expect(screen.queryByText(/already in Stube\.$/)).toBeNull();
    // Named first, whatever else needs attention.
    expect(document.querySelector("dialog details li")?.textContent).toContain(
      name,
    );
  });

  it("a_description_of_a_new_picture_that_cannot_be_read_is_said_at_the_end", async () => {
    open();
    await choose([picked("n.jpg", "N"), picked("n.jpg.json", "{")]);
    await fireEvent.click(
      await screen.findByRole("button", { name: /^Import 1 item/ }),
    );
    await screen.findByText(/The import ended, but it is not complete/);
    expect(alerts()).toContain(
      "1 description in this selection could not be read",
    );
    expect(screen.queryByText(/Everything is done/)).toBeNull();
  });

  it("a_lost_connection_offers_to_check_again", async () => {
    const { server } = open();
    const before = server.state.on;
    server.state.on = (call) =>
      call.route.endsWith("/lookup")
        ? problem(422, { title: "Not now" })
        : before(call);
    await choose([picked("n.jpg", "N")]);
    const again = await screen.findByRole("button", { name: "Try again" });
    expect(alerts()).toContain("Not now");
    server.state.on = before;
    await fireEvent.click(again);
    await screen.findByRole("button", { name: /^Import 1 item/ });
  });

  it("nothing_new_is_said_only_for_what_is_there", async () => {
    const { server } = open();
    server.state.library.set(await blake3Hex(new Blob(["Z"])), "asset");
    await choose([picked("z.jpg", "Z")]);
    await screen.findByText(
      "Everything in this selection is already in Stube.",
    );
    await fireEvent.click(
      screen.getByRole("button", { name: "Choose another export" }),
    );
    await fireEvent.change(await screen.findByLabelText("Export folder"), {
      target: { files: [picked("z.jpg", "Z"), picked("Trash/t.jpg", "T")] },
    });
    await screen.findByText(
      "Everything that is not left out is already in Stube.",
    );
  });

  it("details_for_stored_pictures_are_offered_and_what_gets_none_is_said", async () => {
    const { server } = open();
    await server.put("Phone/z.jpg", "Z");
    await choose([picked("z.jpg", "Z"), picked("z.jpg.json", json())]);
    const add = await screen.findByRole("button", {
      name: "Add details to 1 item",
    });
    expect(
      screen.getByText(
        /1 item already in Stube will get a file with its details from the export/,
      ),
    ).toBeTruthy();
    expect(screen.queryByText(/already in Stube\.$/)).toBeNull();
    await fireEvent.click(add);
    await screen.findByText(/Everything is done/);
    expect(server.files()["Phone/z.jpg.xmp"]).toContain("At the lake");

    await fireEvent.click(
      screen.getByRole("button", { name: "Choose another export" }),
    );
    await fireEvent.change(await screen.findByLabelText("Export folder"), {
      target: {
        files: [
          picked("z.jpg", "Z"),
          picked("z.jpg.json", json({ description: "Another" })),
        ],
      },
    });
    await waitFor(() => {
      expect(alerts()).toContain(
        "1 item already in Stube does not have its details from the export",
      );
    });
    expect(screen.queryByText(/already in Stube\.$/)).toBeNull();
  });

  it("only_phases_are_announced_and_progress_stays_cheap", async () => {
    const view = vi.spyOn(LibraryImport.prototype, "view", "get");
    // Slow enough for the dialog to draw in between.
    open((c) => ({
      ...c,
      api: {
        ...c.api,
        fetch: async (path: string, init?: RequestInit) => {
          await new Promise((resolve) => setTimeout(resolve, 20));
          return c.api.fetch(path, init);
        },
      },
    }));
    const said = new Set<string>();
    const shown = new Set<string>();
    const watch = new MutationObserver(() => {
      for (const status of document.querySelectorAll("dialog [role=status]"))
        said.add(status.textContent.trim());
      shown.add(document.body.textContent);
    });
    watch.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    await choose(files);
    await fireEvent.click(
      await screen.findByRole("button", { name: /^Import 2 items/ }),
    );
    await screen.findByText(/Everything is done/);
    watch.disconnect();
    expect([...shown].some((text) => /\d of \d/.test(text))).toBe(true);
    expect([...said].filter((text) => /\d of \d/.test(text))).toEqual([]);
    expect([...said]).toContain("Importing");
    // Nobody looks: a progress event asks for the phase only.
    view.mockClear();
    mounted.splice(0).forEach((cleanup) => {
      cleanup();
    });
    libraryImport.reset();
    expect(view).not.toHaveBeenCalled();
    view.mockRestore();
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
      call.route === "GET /api/files/v1/spaces"
        ? Response.json({ items: [] })
        : before(call);
    await waitFor(() => {
      expect(
        server.state.calls.some((c) => c.route === "GET /api/files/v1/spaces"),
      ).toBe(true);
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
