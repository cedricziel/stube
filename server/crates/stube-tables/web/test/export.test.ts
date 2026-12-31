import { ProblemError } from "@stube/sdk";
import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import Root from "../src/Root.svelte";
import { Fake, drill, inventory, problem, tableId } from "./fake.ts";

const exportPath = `/api/tables/v1/tables/${tableId}/export`;

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  await page.viewport(360, 740);
});

function open(fake: Fake) {
  const ctx = fake.context(`/table/${tableId}`);
  const result = render(Root, { ctx });
  return {
    ctx,
    result,
    container: result.container,
    view: within(result.container),
  };
}

function isBlob(source: Blob | MediaSource): source is Blob {
  return source instanceof Blob;
}

function captureDownload() {
  const made: Blob[] = [];
  const clicked: { href: string; download: string }[] = [];
  const revoked: string[] = [];
  vi.spyOn(URL, "createObjectURL").mockImplementation((source) => {
    if (!isBlob(source)) throw new Error("expected a Blob archive");
    made.push(source);
    return "blob:export";
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
    revoked.push(url);
  });
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    clicked.push({ href: this.href, download: this.download });
  });
  return { made, clicked, revoked };
}

async function openExport(view: ReturnType<typeof open>["view"]) {
  await fireEvent.click(view.getByRole("button", { name: "Export" }));
  return within(await view.findByRole("dialog", { name: /Export/ }));
}

test("web_export_reader_saves_whole_archive", async () => {
  const bytes = new TextEncoder().encode("PK\u0003\u0004reader archive");
  const fake = new Fake();
  fake.tables = [{ ...inventory, role: "reader" }];
  fake.rows.set(tableId, [drill]);
  fake.archive = new Response(bytes, {
    headers: { "Content-Type": "application/zip" },
  });
  const downloads = captureDownload();
  const { container, view } = open(fake);
  await view.findByText("Drill");
  expect(view.queryByRole("button", { name: "New row" })).toBeNull();

  const dialog = await openExport(view);
  const warning = dialog.getByText(/This exports the whole table/);
  expect(warning.textContent).toContain("including filtered-out rows");
  expect(warning.textContent).toContain(
    "Downloaded copies remain on this device after access is revoked.",
  );
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);
  expect(await axeViolations(container)).toEqual([]);

  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await waitFor(() => {
    expect(downloads.clicked).toHaveLength(1);
  });
  const requests = fake.sent.filter(({ path }) => path === exportPath);
  expect(requests).toHaveLength(1);
  expect(requests[0]?.method).toBe("GET");
  expect([...(requests[0]?.search.keys() ?? [])]).toEqual([]);
  expect(downloads.made).toHaveLength(1);
  const saved = downloads.made[0];
  if (saved === undefined) throw new Error("archive was not saved");
  expect(new Uint8Array(await saved.arrayBuffer())).toEqual(bytes);
  expect(downloads.clicked).toEqual([
    { href: "blob:export", download: "Inventory.zip" },
  ]);
  await waitFor(() => {
    expect(downloads.revoked).toEqual(["blob:export"]);
  });
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
});

test("web_export_names_archive_safely", async () => {
  const fake = new Fake();
  fake.tables = [{ ...inventory, title: "../Home/Inventory" }];
  fake.rows.set(tableId, [drill]);
  fake.archive = new Response("PK", {
    headers: { "Content-Type": "application/zip" },
  });
  const downloads = captureDownload();
  const { view } = open(fake);
  await view.findByText("Drill");
  const dialog = await openExport(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await waitFor(() => {
    expect(downloads.clicked).toHaveLength(1);
  });
  expect(downloads.clicked[0]?.download).toBe("Home Inventory.zip");
});

test("web_export_denial_resets_table_and_saves_nothing", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const downloads = captureDownload();
  const { ctx, container, view } = open(fake);
  await view.findByText("Drill");
  const dialog = await openExport(view);

  fake.denied = 403;
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await view.findByText("Access revoked");
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.queryByText("Drill")).toBeNull();
  expect(container.textContent).not.toContain("12.30");
  expect(ctx.calls.navigate.at(-1)?.path).toBe("/");
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);
  expect(fake.sent.filter(({ path }) => path === exportPath)).toHaveLength(1);
});

test.each([403, 404])(
  "web_export_thrown_problem_%i_resets_table_and_saves_nothing",
  async (status) => {
    const fake = new Fake();
    fake.tables = [inventory];
    fake.rows.set(tableId, [drill]);
    const respond = fake.fetch.bind(fake);
    fake.fetch = async (input, init) => {
      const { pathname } = new URL(input, "https://stube.example");
      if (pathname === exportPath)
        throw new ProblemError(
          {
            type:
              status === 404
                ? "urn:stube:problem:not-found"
                : "urn:stube:problem:forbidden",
            title: status === 404 ? "Not found" : "Access revoked",
            status,
          },
          new Response(null, { status }),
        );
      return respond(input, init);
    };
    const downloads = captureDownload();
    const { ctx, container, view } = open(fake);
    await view.findByText("Drill");
    const dialog = await openExport(view);
    await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
    await view.findByText(status === 404 ? "Not found" : "Access revoked");
    expect(view.queryByRole("dialog")).toBeNull();
    expect(view.queryByText("Drill")).toBeNull();
    expect(container.textContent).not.toContain("12.30");
    expect(ctx.calls.navigate.at(-1)?.path).toBe("/");
    expect(downloads.made).toEqual([]);
    expect(downloads.clicked).toEqual([]);
  },
);

test("web_export_failure_and_wrong_content_download_nothing", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const downloads = captureDownload();
  const { view } = open(fake);
  await view.findByText("Drill");
  const dialog = await openExport(view);

  fake.fail = problem(503, "urn:stube:problem:internal", "Unavailable");
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await dialog.findByText("Unavailable");
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);

  fake.fail = undefined;
  fake.archive = new Response("<html>not a zip</html>", {
    status: 200,
    headers: { "Content-Type": "text/html" },
  });
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await dialog.findByText(/did not send a ZIP/);
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);
  expect(view.queryByRole("dialog")).toBeTruthy();

  fake.archive = new Response("PK", {
    headers: { "Content-Type": "application/zip" },
  });
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await waitFor(() => {
    expect(downloads.clicked).toHaveLength(1);
  });
});

test("web_export_stream_failure_downloads_nothing_and_retries", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const bytes = new TextEncoder().encode("PK\u0003\u0004complete archive");
  let attempts = 0;
  let pulls = 0;
  fake.archive = () => {
    attempts += 1;
    if (attempts === 1) {
      return new Response(
        new ReadableStream<Uint8Array>({
          pull(controller) {
            pulls += 1;
            if (pulls === 1) {
              controller.enqueue(bytes.slice(0, 4));
            } else {
              controller.error(new Error("archive stream failed"));
            }
          },
        }),
        {
          status: 200,
          headers: { "Content-Type": "application/zip" },
        },
      );
    }
    return new Response(bytes, {
      status: 200,
      headers: { "Content-Type": "application/zip" },
    });
  };
  const downloads = captureDownload();
  const { view } = open(fake);
  await view.findByText("Drill");
  const dialog = await openExport(view);

  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  const failure = await dialog.findByRole("alert");
  expect(failure.textContent).toBe("Could not export the table");
  expect(pulls).toBe(2);
  expect(view.queryByRole("dialog")).toBeTruthy();
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);
  expect(downloads.revoked).toEqual([]);

  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await waitFor(() => {
    expect(downloads.clicked).toHaveLength(1);
  });
  expect(attempts).toBe(2);
  expect(downloads.made).toHaveLength(1);
  const saved = downloads.made[0];
  if (saved === undefined) throw new Error("archive was not saved");
  expect(new Uint8Array(await saved.arrayBuffer())).toEqual(bytes);
  expect(downloads.clicked).toEqual([
    { href: "blob:export", download: "Inventory.zip" },
  ]);
  await waitFor(() => {
    expect(downloads.revoked).toEqual(["blob:export"]);
  });
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
});

test("web_export_unmount_ignores_late_archive_without_download", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.archive = new Response("PK", {
    headers: { "Content-Type": "application/zip" },
  });
  let release!: () => void;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  let started!: () => void;
  const waiting = new Promise<void>((resolve) => {
    started = resolve;
  });
  let signal: AbortSignal | null | undefined;
  const respond = fake.fetch.bind(fake);
  fake.fetch = async (input, init) => {
    const { pathname } = new URL(input, "https://stube.example");
    if (pathname === exportPath) {
      signal = init?.signal;
      started();
      await held;
      return respond(input, init);
    }
    return respond(input, init);
  };
  const downloads = captureDownload();
  const { result, view } = open(fake);
  await view.findByText("Drill");
  const dialog = await openExport(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await waiting;

  result.unmount();
  expect(signal?.aborted).toBe(true);
  release();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);
});

test("web_export_session_abort_ignores_late_archive_without_download", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.archive = new Response("PK", {
    headers: { "Content-Type": "application/zip" },
  });
  let release!: () => void;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  let started!: () => void;
  const waiting = new Promise<void>((resolve) => {
    started = resolve;
  });
  let signal: AbortSignal | null | undefined;
  const respond = fake.fetch.bind(fake);
  fake.fetch = async (input, init) => {
    const { pathname } = new URL(input, "https://stube.example");
    if (pathname === exportPath) {
      signal = init?.signal;
      started();
      await held;
      return respond(input, init);
    }
    return respond(input, init);
  };
  const downloads = captureDownload();
  const { ctx, view } = open(fake);
  await view.findByText("Drill");
  const dialog = await openExport(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Save ZIP" }));
  await waiting;

  ctx.window.close();
  await waitFor(() => {
    expect(ctx.signal.aborted).toBe(true);
  });
  expect(signal?.aborted).toBe(true);
  release();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(downloads.made).toEqual([]);
  expect(downloads.clicked).toEqual([]);
});
