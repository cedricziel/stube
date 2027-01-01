import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  insertion,
  isPicture,
  linkTo,
  named,
} from "../src/notes/adding.svelte.ts";
import { nameOf } from "../src/notes/names.ts";
import { uploads } from "../src/upload.ts";
import { axeViolations } from "./axe.ts";
import { fileId, folderId, problem } from "./fixtures.ts";
import {
  BOOK,
  filled,
  type NotesServer,
  notePath,
  openNotes,
} from "./notes-server.ts";

const GARDEN = fileId(11);
const PACKING = fileId(10);
const DAY = "2026-12-29";
const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  vi.useFakeTimers({ now: new Date(2026, 11, 29, 10), toFake: ["Date"] });
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  for (const { id } of uploads.items) uploads.cancel(id);
  uploads.clear();
  uploads.resume();
  await uploads.idle();
  vi.useRealTimers();
  document.body.replaceChildren();
});

const picture = (name = "image.png", type = "image/png"): File =>
  new File(["PNG!"], name, { type });
const carrying = (files: File[], words = "") => ({
  files,
  types: files.length ? ["Files"] : ["text/plain"],
  items: [],
  getData: (type: string) => (type === "text/plain" ? words : ""),
});

/** jsdom has no places in a text, so a drop goes beside it, which is the end of the note. */
const besides = (text: HTMLElement): Element => text.closest(".body") ?? text;
/** Writes what the note says now, as Ctrl+S does. */
const saveNow = (): void => {
  const text = document.querySelector(".cm-content");
  if (text) fireEvent.keyDown(text, { key: "s", ctrlKey: true });
};
const saved = (check: () => void) =>
  waitFor(
    () => {
      saveNow();
      check();
    },
    { timeout: 5000 },
  );

/** Holds uploads back until `go`, and answers them with `answer` when there is one. */
function held(server: NotesServer) {
  const { api } = server;
  let open = (): void => undefined;
  const wait = new Promise<void>((resolve) => (open = resolve));
  // A test that fails before it lets them go must not hold up the others.
  cleanup.push(() => {
    open();
  });
  const now = { answer: undefined as (() => Response) | undefined, go: open };
  server.api = {
    ...api,
    fetch: async (path, init) => {
      if (path === "/api/v1/uploads") {
        const length = Number(new Headers(init?.headers).get("upload-length"));
        // Four bytes are a picture here; a note is longer.
        if (length === 4) {
          await wait;
          if (now.answer) return now.answer();
        }
      }
      return api.fetch(path, init);
    },
  };
  return now;
}

async function open(
  note = GARDEN,
  change: (server: NotesServer) => unknown = () => undefined,
) {
  const server = filled();
  change(server);
  const app = openNotes(server, notePath(note));
  cleanup.push(() => app.unmount());
  const text = await app.ui.findByRole("textbox", { name: /^Text of/ });
  const textOf = (id = note) => server.files.get(id)?.text;
  const names = () =>
    [...server.files.values()]
      .map(({ name }) => name)
      .filter((name) => !name.endsWith(".md"));
  return { ...app, server, text, textOf, names };
}

describe("Adding a picture to a note", () => {
  it("a_pasted_screenshot_goes_beside_the_note_under_its_name", async () => {
    const { text, textOf, server, ui, el } = await open(PACKING);
    fireEvent.paste(text, { clipboardData: carrying([picture()]) });
    await saved(() => {
      expect(textOf()).toContain(`![[Packing list ${DAY}.png]]`);
    });
    expect(textOf()).toContain("Shoes and a map");
    expect(
      [...server.files.values()].find(
        ({ name }) => name === `Packing list ${DAY}.png`,
      )?.parent,
    ).toBe(folderId(2));
    expect(
      await ui.findByRole("img", { name: `Packing list ${DAY}.png` }),
    ).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("no_file_is_written_over", async () => {
    const { text, textOf, names } = await open(GARDEN, (server) =>
      server.files.set(fileId(20), {
        name: `Garden ${DAY}.png`,
        parent: BOOK,
        text: "old",
        version: 1,
      }),
    );
    fireEvent.paste(text, { clipboardData: carrying([picture()]) });
    await saved(() => {
      expect(textOf()).toContain(`![[Garden ${DAY} (1).png]]`);
    });
    expect(names()).toEqual([`Garden ${DAY}.png`, `Garden ${DAY} (1).png`]);
  });

  it("the_link_is_saved_only_when_the_picture_is_there", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { text, textOf, ui, el } = await open(
      GARDEN,
      (server) => (gate = held(server)),
    );
    fireEvent.drop(besides(text), {
      dataTransfer: carrying([picture("Beds.png")]),
    });
    expect(await ui.findByRole("group", { name: "Beds.png" })).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);
    expect(textOf()).toBe("Beans in May");
    gate?.go();
    await saved(() => {
      expect(textOf()).toContain("![[Beds.png]]");
    });
    expect(ui.queryByRole("group", { name: "Beds.png" })).toBeNull();
  });

  it("several_at_once_keep_their_order", async () => {
    const { text, textOf } = await open(GARDEN, (server) =>
      server.files.set(GARDEN, {
        name: "Garden.md",
        parent: BOOK,
        text: "",
        version: 1,
      }),
    );
    const files = ["One.png", "Two.jpg", "Three.webp", "Four.gif"].map((name) =>
      picture(name),
    );
    fireEvent.drop(besides(text), { dataTransfer: carrying(files) });
    await saved(() => {
      expect(textOf()).toBe(
        "![[One.png]]\n![[Two.jpg]]\n![[Three.webp]]\n![[Four.gif]]\n",
      );
    });
  });

  it("a_failed_upload_says_so_there_and_can_be_tried_again", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { text, textOf, ui, el } = await open(
      GARDEN,
      (server) => (gate = held(server)),
    );
    if (gate)
      gate.answer = () =>
        problem(403, "urn:stube:problem:forbidden", "Not allowed");
    fireEvent.paste(text, { clipboardData: carrying([picture("Beds.png")]) });
    gate?.go();
    const again = await ui.findByRole("button", { name: "Try again" });
    expect(ui.getByRole("group", { name: "Beds.png" }).textContent).toContain(
      "Beds.png is not in the note. Not allowed.",
    );
    expect(await axeViolations(el)).toEqual([]);
    expect(textOf()).toBe("Beans in May");
    if (gate) gate.answer = undefined;
    fireEvent.click(again);
    await saved(() => {
      expect(textOf()).toContain("![[Beds.png]]");
    });
  });

  it("a_picture_that_is_too_large_can_only_be_removed", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { text, textOf, ui, names } = await open(
      GARDEN,
      (server) => (gate = held(server)),
    );
    if (gate)
      gate.answer = () =>
        problem(
          413,
          "urn:stube:problem:payload-too-large",
          "Payload too large",
        );
    fireEvent.paste(text, { clipboardData: carrying([picture("Beds.png")]) });
    gate?.go();
    expect(
      await ui.findByText(/larger than this server takes/, {
        selector: ".words",
      }),
    ).toBeTruthy();
    expect(ui.queryByRole("button", { name: "Try again" })).toBeNull();
    fireEvent.click(ui.getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(ui.queryByRole("group", { name: "Beds.png" })).toBeNull();
    });
    expect(textOf()).toBe("Beans in May");
    expect(names()).toEqual([]);
  });

  it("a_note_that_was_left_gets_its_picture_too", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { text, textOf, navigate, ui } = await open(
      GARDEN,
      (server) => (gate = held(server)),
    );
    fireEvent.paste(text, {
      clipboardData: carrying([picture("One.png"), picture("Two.png")]),
    });
    await ui.findByRole("group", { name: "One.png" });
    navigate(notePath(PACKING));
    await ui.findByRole("textbox", { name: "Text of Packing list" });
    gate?.go();
    await saved(() => {
      expect(textOf()).toBe("Beans in May\n![[One.png]]\n![[Two.png]]\n");
    });
    expect(textOf(PACKING)).toBe("Shoes and a map");
  });

  it("the_tab_asks_until_the_picture_is_in_the_note", async () => {
    const asks = (): boolean =>
      !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    let now: ReturnType<typeof held> | undefined;
    const { text, textOf, unmount } = await open(
      GARDEN,
      (server) => (now = held(server)),
    );
    expect(asks()).toBe(false);
    fireEvent.paste(text, { clipboardData: carrying([picture()]) });
    expect(asks()).toBe(true);
    await unmount();
    expect(asks()).toBe(true);
    now?.go();
    await waitFor(() => {
      expect(textOf()).toContain(`![[Garden ${DAY}.png]]`);
    });
    await waitFor(() => {
      expect(asks()).toBe(false);
    });
  });

  it("the_tab_does_not_ask_for_a_picture_that_failed_in_a_closed_window", async () => {
    const asks = (): boolean =>
      !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    let now: ReturnType<typeof held> | undefined;
    const { text, unmount, calls } = await open(
      GARDEN,
      (server) => (now = held(server)),
    );
    if (now)
      now.answer = () =>
        problem(
          413,
          "urn:stube:problem:payload-too-large",
          "Payload too large",
        );
    fireEvent.paste(text, { clipboardData: carrying([picture()]) });
    await unmount();
    expect(asks()).toBe(true);
    now?.go();
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toContain("is not in the note");
    });
    expect(asks()).toBe(false);
  });

  it("a_change_made_meanwhile_stays_in_a_note_that_was_left", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { text, textOf, navigate, ui, server } = await open(
      GARDEN,
      (server) => {
        server.files.set(GARDEN, {
          name: "Garden.md",
          parent: BOOK,
          text: "Beans in May\n\nPeas\n",
          version: 1,
        });
        gate = held(server);
      },
    );
    fireEvent.drop(besides(text), {
      dataTransfer: carrying([picture("Beds.png")]),
    });
    await ui.findByRole("group", { name: "Beds.png" });
    navigate(notePath(PACKING));
    await ui.findByRole("textbox", { name: "Text of Packing list" });
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Beans in May\n\nPeas in June\n",
      version: 2,
    });
    gate?.go();
    await saved(() => {
      expect(textOf()).toContain("![[Beds.png]]");
    });
    expect(textOf()).toContain("Peas in June");
  });

  it("a_note_opened_again_shows_what_is_on_its_way", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { text, textOf, navigate, ui } = await open(
      GARDEN,
      (server) => (gate = held(server)),
    );
    fireEvent.paste(text, { clipboardData: carrying([picture("Beds.png")]) });
    await ui.findByRole("group", { name: "Beds.png" });
    navigate(notePath(PACKING));
    await ui.findByRole("textbox", { name: "Text of Packing list" });
    navigate(notePath(GARDEN));
    expect(await ui.findByRole("group", { name: "Beds.png" })).toBeTruthy();
    gate?.go();
    await saved(() => {
      expect(textOf()).toContain("![[Beds.png]]");
    });
    expect(textOf()?.match(/Beds/g)).toHaveLength(1);
  });

  it("a_new_note_with_only_a_picture_is_kept", async () => {
    let gate: ReturnType<typeof held> | undefined;
    const { ui, navigate, server } = await open(
      GARDEN,
      (server) => (gate = held(server)),
    );
    fireEvent.click(ui.getByRole("button", { name: "New note" }));
    const text = await ui.findByRole("textbox", {
      name: "Text of the new note",
    });
    fireEvent.paste(text, { clipboardData: carrying([picture()]) });
    await ui.findByRole("group", { name: `Note ${DAY}.png` });
    navigate(notePath(PACKING));
    await ui.findByRole("textbox", { name: "Text of Packing list" });
    gate?.go();
    await waitFor(() => {
      expect(
        [...server.files.values()].find(({ name }) => name === "Note.md")?.text,
      ).toBe(`![[Note ${DAY}.png]]\n`);
    });
  });

  it("the_chooser_takes_several_and_says_what_is_no_picture", async () => {
    const { ui, textOf, calls } = await open();
    const input = ui.getByLabelText("Pictures to add");
    const click = vi.spyOn(input, "click");
    fireEvent.click(ui.getByRole("button", { name: "More" }));
    fireEvent.click(
      await ui.findByRole("menuitem", { name: "Add a picture", hidden: true }),
    );
    expect(click).toHaveBeenCalledOnce();
    fireEvent.change(input, {
      target: {
        files: [
          picture("One.png"),
          picture("Two.jpeg"),
          picture("Plan.pdf", "application/pdf"),
        ],
      },
    });
    await saved(() => {
      expect(textOf()).toMatch(/One\.png[^]*Two\.jpeg/);
    });
    expect(textOf()).not.toContain("Plan");
    expect(JSON.stringify(calls)).toContain(
      "Plan.pdf: this kind of file can't be shown in a note",
    );
  });

  it("words_that_bring_a_picture_along_are_pasted_as_words", async () => {
    const { text, names } = await open();
    fireEvent.paste(text, {
      clipboardData: carrying([picture()], "Bread\t12"),
    });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(names()).toEqual([]);
  });

  it("a_person_who_may_only_view_has_no_such_action", async () => {
    const server = filled();
    server.books.splice(
      0,
      1,
      ...server.books.map((one) => ({ ...one, can_edit: false })),
    );
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const page = await app.ui.findByRole("region", { name: "Garden" });
    expect(app.ui.queryByLabelText("Pictures to add")).toBeNull();
    expect(app.ui.queryByRole("button", { name: "More" })).toBeNull();
    fireEvent.drop(page, { dataTransfer: carrying([picture()]) });
    fireEvent.paste(page, { clipboardData: carrying([picture()]) });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(uploads.items).toEqual([]);
  });

  it("a_photo_from_an_iphone_shows_as_the_server_made_it", async () => {
    vi.stubGlobal(
      "URL",
      Object.assign(URL, {
        createObjectURL: () => "blob:made",
        revokeObjectURL: () => undefined,
      }),
    );
    let asked = 0;
    const { ui, server } = await open(GARDEN, (server) => {
      server.files.set(fileId(20), {
        name: "IMG_0042.HEIC",
        parent: BOOK,
        text: "",
        version: 1,
      });
      server.files.set(GARDEN, {
        name: "Garden.md",
        parent: BOOK,
        text: "![[IMG_0042.HEIC]]\n\nBeans",
        version: 1,
      });
      server.fail = (_, path) => {
        if (!path.includes("/thumbnail")) return undefined;
        asked += 1;
        return asked === 1
          ? new Response(null, {
              status: 202,
              headers: { "retry-after": "0.01" },
            })
          : new Response("jpeg");
      };
    });
    const shown = await ui.findByRole("img", { name: "IMG_0042.HEIC" });
    expect(shown.getAttribute("src")).toBe("blob:made");
    expect(
      server.log
        .filter((line) => line.includes("/thumbnail"))
        .every((line) => line.includes("size=large")),
    ).toBe(true);
  });

  it("a_photo_just_added_is_asked_for_by_its_version", async () => {
    vi.stubGlobal(
      "URL",
      Object.assign(URL, {
        createObjectURL: () => "blob:made",
        revokeObjectURL: () => undefined,
      }),
    );
    const { ui, server, text } = await open(GARDEN, (server) => {
      // The pictures of the notebook are read before the new one is there.
      server.files.set(fileId(20), {
        name: "Map.png",
        parent: BOOK,
        text: "",
        version: 1,
      });
      server.files.set(GARDEN, {
        name: "Garden.md",
        parent: BOOK,
        text: "![[Map.png]]\n\nBeans",
        version: 1,
      });
      server.fail = (_, path) =>
        path.includes("/thumbnail") ? new Response("jpeg") : undefined;
    });
    await ui.findByRole("img", { name: "Map.png" });
    fireEvent.paste(text, {
      clipboardData: carrying([picture("IMG_0042.HEIC", "image/heic")]),
    });
    await ui.findByRole("img", { name: "IMG_0042.HEIC" });
    expect(server.log.find((line) => line.includes("/thumbnail"))).toContain(
      "thumbnail?v=2026-12-02T10%3A00%3A01Z&",
    );
  });
});

describe("The name of a picture and the link to it", () => {
  it.each([
    ["image.png", "image/png", "Garden 2026-12-29.png"],
    ["", "image/jpeg", "Garden 2026-12-29.jpg"],
    ["image.HEIC", "", "Garden 2026-12-29.HEIC"],
    ["Beds.jpeg", "image/jpeg", "Beds.jpeg"],
  ])("a_name_says_something %j %j", (name, type, wanted) => {
    expect(named(picture(name, type), "Garden", DAY, "Picture").name).toBe(
      wanted,
    );
  });

  it("a_title_with_signs_makes_a_name_a_link_can_hold", () => {
    expect(named(picture(), "C# [draft] a|b", DAY, "Picture").name).toBe(
      `C draft a b ${DAY}.png`,
    );
  });

  it.each([
    ["Beds.png", "![[Beds.png]]"],
    [
      "Bed #2 (new) [a].png",
      "![Bed 2 (new) a](Bed%20%232%20%28new%29%20%5Ba%5D.png)",
    ],
  ])("a_link_leads_to_it %j", (name, link) => {
    expect(linkTo(name)).toBe(link);
  });

  it.each([
    ["", "", true, "P\n"],
    ["Words\n\n", "\n\nMore", true, "P\n"],
    ["# Title", "", true, "\nP\n"],
    ["Words:", "\nMore", true, "\nP"],
    ["- [ ] ", "\n- [ ] Next", true, "P\n"],
    ["1. Sow", "\n2. Water", true, "\nP"],
    ["| a |", " |", false, " P"],
    ["One", "two", false, " P "],
  ])(
    "a_picture_stands_apart_from_words %j %j",
    (before, after, own, wanted) => {
      expect(insertion("P", own, before, after)).toBe(wanted);
    },
  );

  it("only_pictures_a_browser_or_the_server_can_draw", () => {
    expect(
      [picture("a.png"), picture("a.heic", ""), picture("", "image/webp")].map(
        isPicture,
      ),
    ).toEqual([true, true, true]);
    expect(
      [
        picture("a.svg", "image/svg+xml"),
        picture("a.pdf", "application/pdf"),
      ].map(isPicture),
    ).toEqual([false, false]);
  });

  it("a_picture_does_not_name_the_note", () => {
    expect(nameOf("![[Beds.png]]\n\n# Garden")).toBe("Garden.md");
    expect(nameOf("![[Beds.png|300]]")).toBe("Note.md");
  });
});
