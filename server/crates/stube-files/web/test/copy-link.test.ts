import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";
import { axeViolations } from "./axe.ts";

const DOCS = node(folderId(3), "Docs");
const REPORT = node(fileId(51), "report.pdf");
const NOTES = node(fileId(52), "notes.txt");
const ORIGIN = "http://stube.test";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/** A browser clipboard whose writes are answered by `write`; nothing may be read. */
function clipboard(write: (text: string) => Promise<void> = () => Promise.resolve()) {
  const writeText = vi.fn(write);
  const readText = vi.fn(() => Promise.resolve(""));
  const read = vi.fn(() => Promise.resolve([]));
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText, readText, read },
  });
  return { writeText, readText, read };
}

function open(session: Parameters<typeof filesContext>[0] = {}) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      ...folder(DOCS, [REPORT, NOTES], [node(HOME, "")]),
    },
    ...session,
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const row = (el: HTMLElement, id: string): Promise<HTMLElement> =>
  waitFor(() => {
    const found = el.querySelector<HTMLElement>(`[data-node="${id}"]`);
    if (!found) throw new Error(`no row ${id}`);
    return found;
  });

async function select(el: HTMLElement, id: string): Promise<void> {
  fireEvent.click(await row(el, id));
}

function showDetails(el: HTMLElement): void {
  const details = el.querySelector<HTMLElement>(
    'button[aria-label="Details"]',
  );
  if (!details) throw new Error("no Details button");
  if (details.getAttribute("aria-pressed") !== "true") fireEvent.click(details);
}

const panel = (el: HTMLElement): Promise<HTMLElement> =>
  waitFor(() => {
    const found = el.querySelector<HTMLElement>("section[aria-label=Link]");
    if (!found) throw new Error("no link section");
    return found;
  });

const copyButton = (section: HTMLElement): HTMLButtonElement => {
  const found = [...section.querySelectorAll("button")].find(
    (b) => b.textContent.trim() === "Copy link",
  );
  if (!found) throw new Error("no Copy link");
  return found;
};

describe("Copy a signed-in link", () => {
  it("copy_link_writes_the_canonical_folder_link", async () => {
    const { writeText, readText, read } = clipboard();
    const { el } = open();
    await row(el, REPORT.id);
    showDetails(el);
    const section = await panel(el);

    fireEvent.click(copyButton(section));

    await waitFor(() => {
      expect(section.querySelector("[role=status]")?.textContent).toBe(
        "Link copied.",
      );
    });
    expect(writeText).toHaveBeenCalledTimes(1);
    expect(writeText).toHaveBeenCalledWith(
      `${ORIGIN}/app/files/folder/${DOCS.id}`,
    );
    expect(readText).not.toHaveBeenCalled();
    expect(read).not.toHaveBeenCalled();
  });

  it("copy_link_writes_the_canonical_file_link", async () => {
    const { writeText } = clipboard();
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);

    fireEvent.click(copyButton(await panel(el)));

    await waitFor(() => {
      expect(writeText).toHaveBeenCalledTimes(1);
    });
    expect(writeText).toHaveBeenCalledWith(
      `${ORIGIN}/app/files/file/${REPORT.id}`,
    );
  });

  it("link_has_no_query_fragment_or_credentials", async () => {
    const { writeText } = clipboard();
    const { el } = open({
      route: `/folder/${DOCS.id}?from=elsewhere#frag`,
    });
    await select(el, REPORT.id);
    showDetails(el);
    fireEvent.click(copyButton(await panel(el)));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalled();
    });

    const text = writeText.mock.calls[0]?.[0] ?? "";
    const url = new URL(text);
    expect(text).toBe(url.href);
    expect([url.search, url.hash, url.username, url.password]).toEqual([
      "",
      "",
      "",
      "",
    ]);
    expect(url.pathname).toBe(`/app/files/file/${REPORT.id}`);
    // Hub's own reading (`clients/apps/general/lib/files_link.dart`): `/app/files/{kind}/<global id>`.
    expect(url.pathname).toMatch(
      /^\/app\/files\/(folder|file)\/stube:files:\1:[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/,
    );
  });

  it("the_panel_says_the_link_shares_nothing", async () => {
    clipboard();
    const { el } = open();
    await row(el, REPORT.id);
    showDetails(el);
    const section = await panel(el);

    expect(section.textContent).toContain("signed in");
    expect(section.textContent).toContain("does not share");
    expect(el.querySelector("section[aria-label=Sharing]")).not.toBeNull();
  });

  it("nothing_is_written_read_or_created_without_the_click", async () => {
    const { writeText, readText, read } = clipboard();
    const { el, ctx } = open();
    await select(el, REPORT.id);
    showDetails(el);
    await panel(el);
    await select(el, NOTES.id);
    await waitFor(() => {
      expect(el.querySelector("h2")?.textContent).toBe("notes.txt");
    });

    expect(writeText).not.toHaveBeenCalled();
    expect(readText).not.toHaveBeenCalled();
    expect(read).not.toHaveBeenCalled();
    // The sharing panel's permission check is a POST that reads; nothing is created.
    expect(
      ctx.calls.api.filter(
        (call) => !call.startsWith("GET ") && call !== "POST /api/v1/authz/check",
      ),
    ).toEqual([]);
  });

  it("copying_creates_no_share_and_sends_no_request", async () => {
    clipboard();
    const { el, ctx } = open();
    await select(el, REPORT.id);
    showDetails(el);
    const section = await panel(el);
    const before = ctx.calls.api.length;

    fireEvent.click(copyButton(section));
    await waitFor(() => {
      expect(section.querySelector("[role=status]")).not.toBeNull();
    });

    expect(ctx.calls.api.length).toBe(before);
  });

  it("refused_write_shows_a_selectable_link", async () => {
    clipboard(() => Promise.reject(new DOMException("no", "NotAllowedError")));
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);
    const section = await panel(el);

    fireEvent.click(copyButton(section));

    const field = await waitFor(() => {
      const input = section.querySelector<HTMLInputElement>("input");
      if (!input) throw new Error("no field");
      return input;
    });
    expect(field.value).toBe(`${ORIGIN}/app/files/file/${REPORT.id}`);
    expect(field.readOnly).toBe(true);
    expect(section.querySelector("label")?.textContent).toContain(
      "report.pdf",
    );
    expect(section.textContent).toContain("could not be copied");
    expect(section.textContent).not.toContain("Link copied.");
    const selectAll = vi.spyOn(field, "select");
    fireEvent.focus(field);
    expect(selectAll).toHaveBeenCalled();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("a_missing_clipboard_is_a_refusal_too", async () => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: undefined,
    });
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);
    const section = await panel(el);

    fireEvent.click(copyButton(section));

    await waitFor(() => {
      expect(section.querySelector("input")?.value).toBe(
        `${ORIGIN}/app/files/file/${REPORT.id}`,
      );
    });
  });

  it("refused_link_does_not_follow_the_selection", async () => {
    clipboard(() => Promise.reject(new DOMException("no", "NotAllowedError")));
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);
    fireEvent.click(copyButton(await panel(el)));
    await waitFor(() => {
      expect(el.querySelector("section[aria-label=Link] input")).not.toBeNull();
    });

    await select(el, NOTES.id);

    await waitFor(() => {
      expect(el.querySelector("h2")?.textContent).toBe("notes.txt");
    });
    const section = await panel(el);
    expect(section.querySelector("input")).toBeNull();
    expect(section.textContent).not.toContain("report.pdf");
    expect(section.textContent).not.toContain("could not be copied");
    expect(copyButton(section)).toBeTruthy();
  });

  it("copied_message_does_not_follow_the_selection", async () => {
    clipboard();
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);
    const section = await panel(el);
    fireEvent.click(copyButton(section));
    await waitFor(() => {
      expect(section.querySelector("[role=status]")?.textContent).toBe(
        "Link copied.",
      );
    });

    await select(el, NOTES.id);

    await waitFor(() => {
      expect(el.querySelector("h2")?.textContent).toBe("notes.txt");
    });
    expect((await panel(el)).querySelector("[role=status]")?.textContent).toBe(
      "",
    );
  });

  it("late_answer_for_another_item_is_ignored", async () => {
    let refuse: () => void = () => undefined;
    clipboard(
      () =>
        new Promise<void>((_, reject) => {
          refuse = () => {
            reject(new DOMException("no", "NotAllowedError"));
          };
        }),
    );
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);
    fireEvent.click(copyButton(await panel(el)));

    await select(el, NOTES.id);
    await waitFor(() => {
      expect(el.querySelector("h2")?.textContent).toBe("notes.txt");
    });
    refuse();
    await new Promise((resolve) => setTimeout(resolve, 0));

    const section = await panel(el);
    expect(section.querySelector("input")).toBeNull();
    expect(section.textContent).not.toContain("could not be copied");
    expect(section.textContent).not.toContain("Link copied.");
  });

  it("public_link_window_offers_no_signed_in_link", async () => {
    const { writeText } = clipboard();
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: "/",
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: DOCS.id, type: "files/folder" }],
      },
      api: folder(DOCS, [REPORT], [node(HOME, "")]),
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    await row(el, REPORT.id);

    expect(el.textContent).not.toContain("Copy link");
    expect(el.querySelector("section[aria-label=Link]")).toBeNull();
    expect(writeText).not.toHaveBeenCalled();
  });

  it("the_copy_button_passes_axe", async () => {
    clipboard();
    const { el } = open();
    await select(el, REPORT.id);
    showDetails(el);
    await panel(el);

    expect(await axeViolations(el)).toEqual([]);
  });
});
