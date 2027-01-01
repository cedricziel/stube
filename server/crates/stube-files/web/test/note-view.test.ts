import { render } from "@testing-library/svelte";
import { fireEvent, waitFor } from "@testing-library/dom";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import NoteView from "../src/NoteView.svelte";
import { pathId } from "../src/api.ts";
import { mount } from "./mount.ts";
import { type NotePart, parseNote } from "../src/note-tree.ts";
import { axeViolations } from "./axe.ts";
import {
  SPACES,
  fileId,
  filesContext,
  folderId,
  node,
  nodePath,
  pathPath,
  problem,
} from "./fixtures.ts";

const { fromMarkdown } = vi.hoisted(() => ({ fromMarkdown: vi.fn() }));
vi.mock("mdast-util-from-markdown", async (original) => {
  const real = await original<typeof import("mdast-util-from-markdown")>();
  return {
    ...real,
    fromMarkdown: fromMarkdown.mockImplementation(
      real.fromMarkdown as () => unknown,
    ),
  };
});

const show = (source: string): HTMLElement => {
  const tree = parseNote(source);
  if (!tree) throw new Error("shown as source");
  return render(NoteView, { tree }).container;
};
const all = (el: Element, selector: string): string[] =>
  [...el.querySelectorAll(selector)].map((e) => e.textContent.trim());

describe("A formatted note", () => {
  it("headings_lists_checkboxes_and_tables_are_shown", async () => {
    const el = show(
      [
        "# Pancakes",
        "",
        "Mix **well**, then *wait*.",
        "Two lines",
        "stay two lines.",
        "",
        "- [x] Milk",
        "- [ ] Eggs",
        "",
        "3. Fry",
        "4. Eat",
        "",
        "| What | How much |",
        "| --- | ---: |",
        "| Flour | 250 g |",
        "",
        "> Grandma's recipe",
        "",
        "```",
        "let a = 1;",
        "```",
      ].join("\n"),
    );
    expect(all(el, "h2")).toEqual(["Pancakes"]);
    expect(all(el, "strong, em")).toEqual(["well", "wait"]);
    expect(el.textContent).toContain("Two lines\nstay two lines.");
    expect(all(el, "ul > li")).toEqual(["Milk", "Eggs"]);
    expect(
      [...el.querySelectorAll("[role=img]")].map((box) =>
        box.getAttribute("aria-label"),
      ),
    ).toEqual(["Done", "Not done"]);
    expect(el.querySelector("ol")?.start).toBe(3);
    expect(all(el, "th[scope=col]")).toEqual(["What", "How much"]);
    expect(all(el, "td")).toEqual(["Flour", "250 g"]);
    expect(all(el, "blockquote")).toEqual(["Grandma's recipe"]);
    expect(all(el, "pre")).toEqual(["let a = 1;"]);
    expect(await axeViolations(el)).toEqual([]);
  });

  it("html_in_a_note_is_text", () => {
    const html =
      '<dialog open><button onclick="window.pwned=1">Sign in</button></dialog>';
    const el = show(
      `${html}\n\nInline <b style="position:fixed">bold</b> and <img src=x onerror=window.pwned=1>`,
    );
    expect(el.textContent).toContain(html);
    expect(el.textContent).toContain('<b style="position:fixed">bold</b>');
    expect(
      el.querySelector("dialog, button, b, img, input, form, [style]"),
    ).toBeNull();
    expect(Reflect.get(window, "pwned")).toBeUndefined();
  });

  it.each([
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "java&#10;script:alert(1)",
    "data:text/html,hi",
    "blob:https://stube.test/1",
    "file:///etc/passwd",
    "https://user:secret@example.com/",
  ])("a_script_link_is_text: %s", (target) => {
    const el = show(`See [the map](${target}).`);
    expect(el.querySelector("a")).toBeNull();
    expect(el.textContent.trim()).toBe(`See [the map](${target}).`);
  });

  it("a_link_says_where_it_goes", () => {
    const el = show(
      [
        "[https://bank.example](https://evil.example/login)",
        "[Recipe](https://food.example/pancakes)",
        "https://plain.example/a",
        "[https://аpple.example](https://аpple.example)",
        "[Call](tel:+49%2030%201234)",
        "[Write](mailto:sam@example.com?bcc=eve@example.com&body=hi)",
      ].join("\n\n"),
    );
    const links = [...el.querySelectorAll("a")];
    expect(links.map((a) => a.textContent.replace(/\s+/g, " ").trim())).toEqual(
      [
        "https://bank.example (evil.example)",
        "Recipe (food.example)",
        "https://plain.example/a",
        "https://аpple.example (xn--pple-43d.example)",
        "Call (+49301234)",
        "Write (sam@example.com)",
      ],
    );
    expect(links.map((a) => a.getAttribute("href"))).toEqual([
      "https://evil.example/login",
      "https://food.example/pancakes",
      "https://plain.example/a",
      "https://xn--pple-43d.example/",
      "tel:+49301234",
      "mailto:sam@example.com",
    ]);
    for (const a of links) {
      expect(a.target).toBe("_blank");
      expect(a.rel).toBe("noopener noreferrer");
    }
  });

  it("a_link_by_reference_and_a_relative_one", () => {
    const el = show(
      "[Map][m], [Bad][b] and [Packing](packing.md)\n\n[m]: https://map.example\n[b]: javascript:1",
    );
    expect(all(el, "a")).toEqual(["Map (map.example)"]);
    expect(el.textContent).toContain("[Bad][b] and Packing");
    // Without a place to go to, it is only its words.
    expect(el.querySelector("[role=link]")).toBeNull();
  });

  it("a_picture_from_the_internet_is_a_link", () => {
    const el = show(
      "![Beach](https://pictures.example/a.png) ![](https://x.example/b.png) ![Map](map.png)\n\n[![Icon](https://i.example/i.png)](https://home.example)",
    );
    expect(el.querySelector("img")).toBeNull();
    expect(all(el, "a")).toEqual([
      "Beach (pictures.example)",
      "Picture (x.example)",
      "Icon (home.example)",
    ]);
    expect(el.textContent).toContain("Map");
  });

  it("deep_nesting_falls_back_to_the_source", () => {
    const quotes = (n: number) => "> ".repeat(n) + "deep";
    expect(parseNote(quotes(90))).not.toBeNull();
    expect(parseNote(quotes(120))).toBeNull();
    expect(parseNote(quotes(20_000))).toBeNull();
  });

  it("a_note_with_very_many_parts_falls_back_to_the_source", () => {
    // The tree is given: reading a note of that size is most of the work, and not what is asked here.
    const parts = (count: number) => {
      const children = Array.from({ length: count }, () => ({
        type: "thematicBreak",
      }));
      fromMarkdown.mockReturnValueOnce({ type: "root", children });
      return parseNote("---");
    };
    expect(parts(20_000)?.length).toBe(20_000);
    expect(parts(20_001)).toBeNull();
  });

  const MOST = 1024 * 1024;
  it.each([
    ["emphasis that never ends", "*_".repeat(MOST / 2)],
    ["quotes in quotes", "> ".repeat(MOST / 2)],
    ["lists in lists", "- ".repeat(MOST / 2) + "a"],
    ["a few lists in lists", "- ".repeat(5000) + "a"],
    ["numbers in numbers", "1. ".repeat(5000) + "a"],
    ["brackets", "[".repeat(MOST)],
    ["very many items", "- [ ] a\n".repeat(MOST / 8)],
  ])("a_hopeless_note_is_not_parsed: %s", (_name, source) => {
    fromMarkdown.mockClear();
    expect(parseNote(source)).toBeNull();
    expect(fromMarkdown).not.toHaveBeenCalled();
  });

  it("a_long_line_of_dashes_is_still_a_line", () => {
    expect(
      all(show(`Trip\n\n${"-".repeat(200)}\n\n${"* ".repeat(60)}`), "hr"),
    ).toHaveLength(2);
  });

  const TENT = [{ is: "text", text: "Tent" }] as const;
  it.each<[string, NotePart, string]>([
    [
      "list",
      {
        is: "ul",
        parts: Array.from({ length: 401 }, () => ({
          is: "li",
          done: null,
          parts: TENT,
        })),
      },
      "li",
    ],
    [
      "table",
      {
        is: "table",
        rows: Array.from({ length: 401 }, () => [{ align: null, parts: TENT }]),
      },
      "tr",
    ],
  ])("a_long_note_is_drawn_in_slices: %s", async (_name, long, part) => {
    vi.useFakeTimers();
    try {
      const el = render(NoteView, { tree: [long] }).container;
      const drawn = () => el.querySelectorAll(part).length;
      expect(drawn()).toBe(200);
      // Between two slices the page is free: each waits for a timer of its own.
      vi.runOnlyPendingTimers();
      await tick();
      expect(drawn()).toBe(400);
      vi.runOnlyPendingTimers();
      await tick();
      expect(drawn()).toBe(401);
    } finally {
      vi.useRealTimers();
    }
  });

  it("properties_at_the_top_are_plain_text", () => {
    const el = show("---\ntitle: Trip\ntags: [a]\n---\n# Trip\n\n---\n\nEnd");
    expect(all(el, "pre")).toEqual(["title: Trip\ntags: [a]"]);
    expect(all(el, "h2")).toEqual(["Trip"]);
    expect(el.querySelectorAll("hr")).toHaveLength(1);
    // A line across the page at the top is no list of properties.
    expect(all(show("---\n\nText\n\n---"), "pre")).toEqual([]);
  });
});

const NOTE = node(fileId(81), "Pancakes.md", { media_type: "text/markdown" });
const content = `GET /api/files/v1/files/${pathId(NOTE.id)}/content?disposition=inline`;
const cleanup: (() => unknown)[] = [];

/** jsdom has no workers: this one parses in the page, or never answers. */
let stuck = false;
let ended = 0;
class PageWorker extends EventTarget {
  onmessage: ((event: MessageEvent) => void) | null = null;
  postMessage(text: string): void {
    if (!stuck)
      queueMicrotask(() =>
        this.onmessage?.(
          new MessageEvent("message", { data: parseNote(text) }),
        ),
      );
  }
  terminate(): void {
    ended += 1;
  }
}
beforeEach(() => {
  stuck = false;
  ended = 0;
  vi.stubGlobal("Worker", PageWorker);
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

function open(api: Record<string, unknown>, guest = false) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${NOTE.id}`,
    api: { ...SPACES, [nodePath(NOTE.id)]: NOTE, ...api },
    ...(guest
      ? {
          session: { kind: "link" as const },
          intent: {
            kind: "open" as const,
            objects: [{ id: NOTE.id, type: "files/file" }],
          },
        }
      : {}),
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}
const SOURCE = "# Pancakes\n\n- [ ] Milk";
const served = { [content]: () => new Response(SOURCE) };
const button = (el: HTMLElement, name: string) =>
  waitFor(() => {
    const found = [...el.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === name,
    );
    if (!found) throw new Error(`no ${name}`);
    return found;
  });

describe("A note's page", () => {
  it("a_note_opens_formatted_and_shows_its_source", async () => {
    const { el } = open(served);
    await waitFor(() => {
      expect(all(el, "h2")).toEqual(["Pancakes"]);
    });
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.click(await button(el, "Source"));
    await waitFor(() => {
      expect(el.querySelector("pre")?.textContent).toBe(SOURCE);
    });
    fireEvent.click(await button(el, "Formatted"));
    await waitFor(() => {
      expect(all(el, "h2")).toEqual(["Pancakes"]);
    });
  });

  it("a_note_that_takes_too_long_shows_its_source", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    stuck = true;
    const { el } = open(served);
    await vi.waitFor(async () => {
      await vi.advanceTimersByTimeAsync(1000);
      expect(el.querySelector("pre")?.textContent).toBe(SOURCE);
    });
    expect(el.textContent).toContain("too long or too complex to format");
    expect(ended).toBe(1);
    expect(el.textContent).not.toContain("Formatted");
  });

  it("without_access_nothing_is_shown", async () => {
    const { el } = open({
      [content]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found here"),
    });
    await waitFor(() => {
      expect(el.textContent).toContain("Not found here");
    });
    expect(el.querySelector("article, pre")).toBeNull();
  });

  it("a_guest_reads_a_note_formatted_and_changes_nothing_in_it", async () => {
    const { el } = open(served, true);
    await waitFor(() => {
      expect(all(el, "h2")).toEqual(["Pancakes"]);
    });
    // A box only shows what is done.
    expect(
      el.querySelector("article [role=img]")?.getAttribute("aria-label"),
    ).toBe("Not done");
    expect(
      el.querySelector(
        "input, textarea, [contenteditable], [role=checkbox], [role=textbox]",
      ),
    ).toBeNull();
    const buttons = [...el.querySelectorAll("button")].map((b) =>
      b.textContent.trim(),
    );
    expect(buttons).toEqual(["Source", "Download"]);
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.click(await button(el, "Source"));
    await waitFor(() => {
      expect(el.querySelector("pre")?.textContent).toBe(SOURCE);
    });
  });

  const ROOT = node(folderId(85), "Trips", { parent: null });
  const FRANCE = node(folderId(86), "France", { parent: ROOT.id });
  const PLAN = node(NOTE.id, "Plan.md", {
    media_type: "text/markdown",
    parent: FRANCE.id,
  });
  const beside = node(fileId(87), "Tent.md", {
    media_type: "text/markdown",
    parent: FRANCE.id,
  });
  const above = node(fileId(88), "Packing list.md", {
    media_type: "text/markdown",
    parent: ROOT.id,
  });
  const LINKS =
    "# Plan\n\n[[Tent]] [list](../Packing%20list.md) [[Secret]] [out](../../Secret.md) [gone](Gone.md) [top](#Plan)";
  const nothing = { items: [], next_cursor: null, state: "s1" };
  const byName = (folder: string, name: string) =>
    `GET /api/files/v1/folders/${pathId(folder)}/children?sort=name&order=asc&name=${name}&limit=200`;
  const links = (el: HTMLElement) => all(el, "article [role=link], article a");

  it("a_guest_follows_links_inside_the_shared_folder_only", async () => {
    const asked: string[] = [];
    const answer = (key: string, items: unknown[] = []) => ({
      [key]: () => {
        asked.push(key);
        return Response.json({ ...nothing, items });
      },
    });
    const { el, ctx } = open(
      {
        [nodePath(NOTE.id)]: PLAN,
        [pathPath(NOTE.id)]: { items: [ROOT, FRANCE] },
        [content]: () => new Response(LINKS),
        ...answer(byName(FRANCE.id, "Tent.md"), [beside]),
        ...answer(byName(FRANCE.id, "Tent.markdown")),
        ...answer(byName(ROOT.id, "Packing+list.md"), [above]),
        ...answer(byName(FRANCE.id, "Secret.md")),
        ...answer(byName(FRANCE.id, "Secret.markdown")),
        ...answer(byName(FRANCE.id, "Gone.md")),
      },
      true,
    );
    await waitFor(() => {
      expect(links(el)).toEqual(["Tent", "list", "top"]);
    });
    // The words of the others stand as they are, and a link out of the folder asks the server nothing.
    expect(all(el, "article p")).toEqual(["Tent list Secret out gone top"]);
    expect(asked).toHaveLength(6);
    fireEvent.click(
      [...el.querySelectorAll("article [role=link]")][1] as HTMLElement,
    );
    await waitFor(() => {
      expect(ctx.calls.navigate).toContainEqual({
        path: `/file/${above.id}?from=${encodeURIComponent(ROOT.id)}`,
        replace: false,
      });
    });
  });

  /** A note with links to the files `names` beside it, each answered by `answer`. */
  const openLinking = (
    names: readonly string[],
    answer: (name: string, asked: number) => Response,
  ) => {
    let asked = 0;
    const { el } = open(
      {
        [nodePath(NOTE.id)]: PLAN,
        [pathPath(NOTE.id)]: { items: [ROOT, FRANCE] },
        [content]: () =>
          new Response(
            names.map((name) => `[${name}](${name}.txt)`).join("\n\n"),
          ),
        ...Object.fromEntries(
          names.map((name) => [
            byName(FRANCE.id, `${name}.txt`),
            () => answer(name, ++asked),
          ]),
        ),
      },
      true,
    );
    return { el, asked: () => asked };
  };
  const numbered = (count: number) =>
    Array.from({ length: count }, (_, i) => `n${String(i)}`);
  const foundOne = (name: string) =>
    Response.json({
      ...nothing,
      items: [
        node(fileId(100 + Number(name.slice(1))), `${name}.txt`, {
          parent: FRANCE.id,
        }),
      ],
    });

  it("a_lost_lookup_costs_a_guest_one_link", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { el } = openLinking(numbered(10), (name) => {
      if (name === "n1") throw new TypeError("Failed to fetch");
      return foundOne(name);
    });
    await waitFor(() => {
      expect(links(el)).toEqual(numbered(10).filter((name) => name !== "n1"));
    });
  });

  it("a_busy_server_is_asked_no_more_and_found_links_stay", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { el, asked } = openLinking(numbered(60), (name) =>
      Number(name.slice(1)) < 8
        ? foundOne(name)
        : problem(429, "urn:stube:problem:rate-limited"),
    );
    await waitFor(() => {
      expect(links(el)).toEqual(numbered(8));
    });
    // Four are asked for at a time, so a few more were on their way.
    expect(asked()).toBeLessThanOrEqual(12);
  });

  it("a_note_of_many_links_asks_for_a_hundred", async () => {
    const { el, asked } = openLinking(numbered(150), foundOne);
    await waitFor(() => {
      expect(links(el)).toEqual(numbered(100));
    });
    expect(asked()).toBe(100);
  });

  it("a_note_shared_alone_leads_to_no_other_file", async () => {
    const { el } = open({ [content]: () => new Response(LINKS) }, true);
    await waitFor(() => {
      expect(all(el, "article p")).toEqual(["Tent list Secret out gone top"]);
    });
    expect(links(el)).toEqual(["top"]);
  });

  it("a_guest_loads_no_picture_of_a_note", async () => {
    const { el } = open(
      {
        [content]: () =>
          new Response(
            "# Trip\n\n![Map](https://x.example/a.png) ![Tent](tent.png) ![[boat.png]]",
          ),
      },
      true,
    );
    await waitFor(() => {
      expect(all(el, "h2")).toEqual(["Trip"]);
    });
    expect(
      el.querySelector("img, picture, iframe, [src], [style*=url]"),
    ).toBeNull();
    expect(all(el, "article p")).toEqual(["Map (x.example) Tent boat.png"]);
    expect(el.querySelector("article a")?.getAttribute("rel")).toBe(
      "noopener noreferrer",
    );
  });
});
