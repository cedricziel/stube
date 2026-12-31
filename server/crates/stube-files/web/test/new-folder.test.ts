import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  SPACES,
  childrenPath,
  filesContext,
  folder,
  folderId,
  node,
  placed,
  placedPath,
  problem,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");
const TAXES = node(folderId(30), "Taxes");
const CREATE = "POST /api/files/v1/folders";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(
  create: (request: Request) => Promise<Response>,
  locale = "en",
) {
  const el = document.createElement("div");
  document.body.append(el);
  let created = false;
  const ctx = filesContext({
    session: { locale },
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      ...folder(DOCS, [], [node(HOME, "")]),
      [childrenPath(DOCS.id)]: () =>
        Response.json({
          items: created ? [TAXES] : [],
          next_cursor: null,
          state: "s1",
        }),
      [placedPath(DOCS.id)]: (request: Request) =>
        placed(() => (created ? [TAXES] : []))(request),
      [CREATE]: async (request: Request) => {
        const response = await create(request);
        created = response.ok;
        return response;
      },
    },
  });
  // German loads its texts first.
  const handle = mount(el, ctx);
  cleanup.push(async () => (await handle).unmount());
  return { el, ctx };
}

const newFolderButton = (el: HTMLElement): HTMLElement | undefined =>
  [...el.querySelectorAll<HTMLElement>(".bar button")].find(
    (candidate) =>
      ["New folder", "Neuer Ordner"].includes(candidate.textContent.trim()),
  );

async function name(el: HTMLElement, value: string): Promise<HTMLElement> {
  const button = await waitFor(() => {
    const found = newFolderButton(el);
    if (!found) throw new Error("no New folder button");
    return found;
  });
  fireEvent.click(button);
  const dialog = await waitFor(() => {
    const found = el.querySelector<HTMLElement>("dialog[open]");
    if (!found) throw new Error("no dialog");
    return found;
  });
  const input = dialog.querySelector<HTMLInputElement>("input");
  if (!input) throw new Error("no name field");
  fireEvent.input(input, { target: { value } });
  const form = dialog.querySelector("form");
  if (!form) throw new Error("no form");
  fireEvent.submit(form);
  return dialog;
}

describe("New folder", () => {
  it("new_folder_appears_selected", async () => {
    let body: unknown = null;
    const { el } = open(async (request) => {
      body = await request.json();
      return Response.json({ id: TAXES.id }, { status: 201 });
    });
    const dialog = await name(el, "  Taxes ");

    await waitFor(() => {
      expect(dialog.hasAttribute("open")).toBe(false);
    });
    expect(body).toEqual({ parent: DOCS.id, name: "Taxes" });
    const row = await waitFor(() => {
      const found = el
        .querySelector(`[data-node="${TAXES.id}"]`)
        ?.closest("[role=option]");
      if (!found) throw new Error("no Taxes row");
      return found;
    });
    expect(row.getAttribute("aria-selected")).toBe("true");
  });

  const taken = () =>
    Promise.resolve(
      problem(409, "urn:stube:problem:files:name-conflict", "Name taken", {
        detail: "An item with this name already exists here",
        existing: TAXES.id,
      }),
    );

  it.each([
    ["en", "Something with this name is already here."],
    ["de", "Hier gibt es schon etwas mit diesem Namen."],
  ])("taken_name_shows_in_the_field_in_%s", async (locale, words) => {
    const { el } = open(taken, locale);
    const dialog = await name(el, "Taxes");
    await waitFor(() => {
      expect(dialog.textContent).toContain(words);
    });
    expect(dialog.textContent).not.toContain("An item with this name");
    expect(dialog.hasAttribute("open")).toBe(true);
  });

  it.each([
    ["en", "a/b", "A name can't contain / or \\."],
    ["de", "a\\b", "Ein Name darf weder / noch \\ enthalten."],
  ])(
    "a_slash_is_named_before_anything_is_sent_in_%s",
    async (locale, value, words) => {
      const create = vi.fn(taken);
      const { el } = open(create, locale);
      const dialog = await name(el, value);
      await waitFor(() => {
        expect(dialog.textContent).toContain(words);
      });
      expect(create).not.toHaveBeenCalled();
    },
  );

  it("listing_failure_after_create_still_closes", async () => {
    const { el, ctx } = open(() =>
      Promise.resolve(Response.json({ id: TAXES.id }, { status: 201 })),
    );
    await waitFor(() => {
      expect(ctx.calls.window).toContainEqual(["setTitle", "Docs"]);
    });
    // Asking where it goes in the list fails.
    const { api } = ctx;
    const fetch = api.fetch.bind(api);
    api.fetch = (path, init) =>
      `${init?.method ?? "GET"} ${path}`.startsWith(placedPath(DOCS.id))
        ? Promise.reject(new TypeError("Failed to fetch"))
        : fetch(path, init);
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const dialog = await name(el, "Taxes");
    await waitFor(() => {
      expect(dialog.hasAttribute("open")).toBe(false);
    });
    expect(ctx.calls.toast.at(-1)?.message).toBe(
      "Taxes was created, but the list could not be refreshed.",
    );
  });

  it("answer_from_an_earlier_opening_is_ignored", async () => {
    let answer: (response: Response) => void = () => undefined;
    const { el } = open(
      () =>
        new Promise<Response>((resolve) => {
          answer = resolve;
        }),
    );
    const first = await name(el, "Taxes");
    // Cancel while the create is pending, then open the dialog again.
    const cancel = [...first.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Cancel",
    );
    if (!cancel) throw new Error("no Cancel button");
    fireEvent.click(cancel);
    const button = newFolderButton(el);
    if (!button) throw new Error("no New folder button");
    fireEvent.click(button);
    await waitFor(() => {
      expect(first.hasAttribute("open")).toBe(true);
    });
    answer(
      problem(409, "urn:stube:problem:files:name-conflict", "Name taken", {
        detail: "Taken.",
      }),
    );
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(first.textContent).not.toContain("Taken.");
    expect(first.hasAttribute("open")).toBe(true);
  });
});
