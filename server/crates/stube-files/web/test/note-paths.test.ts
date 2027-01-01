/** Ordinary links between files, `[the list](Trips/Packing%20list.md)`, as other programs write them. */
import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { axeViolations } from "./axe.ts";
import { fileId, folderId } from "./fixtures.ts";
import { BOOK, HOME, filled, notePath, openNotes } from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { enter, write } from "./writing.ts";

const TRIPS = folderId(2);
const PACKING = fileId(10);
const GARDEN = fileId(11);
const LAKE = fileId(20);
const UEBER = fileId(21);
const FULL = fileId(22);
const PLAN = fileId(23);
const SECRET = fileId(24);
const NESTED = fileId(25);
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** The page of `note` with one link to `address`; with `reads`, for a person who may not write. */
function open(address: string, { note = GARDEN, reads = true } = {}) {
  const server = filled();
  if (reads)
    server.books.splice(
      0,
      1,
      ...server.books.slice(0, 1).map((one) => ({ ...one, can_edit: false })),
    );
  const add = (id: string, name: string, parent: string, text = ""): void => {
    server.files.set(id, { name, parent, text, version: 1 });
  };
  add(LAKE, "Lake.md", TRIPS, "Cold water\n\n## My boats\n\nTwo of them");
  // One name in two forms: here with the dots as a sign of their own.
  add(UEBER, "U\u0308bersicht.md", TRIPS, "All of it");
  add(FULL, "100%.md", BOOK, "Done");
  add(PLAN, "Plan.pdf", TRIPS);
  add(SECRET, "Secret.md", HOME, "Not for this notebook");
  add(NESTED, "Lake.md", BOOK, "Another lake");
  const file = server.files.get(note);
  if (file) file.text = `# Start\n\nSee [the other](${address}).`;
  const app = openNotes(server, notePath(note));
  cleanup.push(() => app.unmount());
  return { ...app, server };
}

describe("Ordinary links in Notes", () => {
  it.each([
    ["Trips/Packing%20list.md", GARDEN, PACKING],
    ["<Trips/Packing list.md>", GARDEN, PACKING],
    ["trips/LAKE.md", GARDEN, LAKE],
    ["./Trips//Lake.md", GARDEN, LAKE],
    ["Trips/Übersicht.md", GARDEN, UEBER],
    ["Trips/%C3%9Cbersicht.md", GARDEN, UEBER],
    ["Trips/U%CC%88bersicht.md", GARDEN, UEBER],
    ["100%.md", GARDEN, FULL],
    ["Lake.md", PACKING, LAKE],
    ["../Lake.md", PACKING, NESTED],
    ["../Gone/../Garden.md", PACKING, GARDEN],
  ])("an_address_opens_its_note: %s", async (address, note, target) => {
    const { ui, calls } = open(address, { note });
    fireEvent.click(await ui.findByRole("link", { name: "the other" }));
    await waitFor(() => {
      expect(calls.navigate.at(-1)?.path).toBe(notePath(target));
    });
    expect(calls.toast).toEqual([]);
  });

  it.each(["My%20boats", "my-boats"])(
    "a_link_goes_to_its_heading: %s",
    async (heading) => {
      const { ui, el } = open(`Trips/Lake.md#${heading}`);
      const link = await ui.findByRole("link", { name: "the other" });
      expect(await axeViolations(el)).toEqual([]);
      fireEvent.click(link);
      expect(await ui.findByText("Two of them")).toBeTruthy();
      await waitFor(() => {
        expect(document.activeElement?.textContent).toBe("My boats");
      });
    },
  );

  it("a_heading_in_the_same_note", async () => {
    const { ui, calls } = open("#Start");
    fireEvent.click(await ui.findByRole("link", { name: "the other" }));
    expect(document.activeElement?.textContent).toBe("Start");
    expect(calls.navigate).toEqual([]);
  });

  it("another_file_opens_in_files", async () => {
    const { ui, calls } = open("Trips/Plan.pdf");
    fireEvent.click(await ui.findByRole("link", { name: "the other" }));
    await waitFor(() => {
      expect(calls.openModule).toEqual([
        { moduleId: "files", path: `/file/${PLAN}` },
      ]);
    });
    expect(calls.navigate).toEqual([]);
  });

  it.each([
    // A rename and a move do not read this as a link to the note either.
    ["Trips/Lake", "There is no file called Lake here."],
    // The same words for a file that is missing and for one the person may not see.
    ["Trips/Gone.md", "There is no note called Gone here."],
    ["Trips/Gone.pdf", "There is no file called Gone.pdf here."],
    ["Trips", "There is no file called Trips here."],
    [
      "../Secret.md",
      "This link leads out of the notebook, so it does not open.",
    ],
    [
      "Trips/../../Secret.md",
      "This link leads out of the notebook, so it does not open.",
    ],
    ["/Lake.md", "This link leads out of the notebook, so it does not open."],
  ])("what_does_not_open_says_so: %s", async (address, words) => {
    const { ui, calls, server } = open(address);
    fireEvent.click(await ui.findByRole("link", { name: "the other" }));
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe(words);
    });
    expect(calls.navigate).toEqual([]);
    expect(calls.openModule).toEqual([]);
    expect(server.files.size).toBe(9);
  });

  it.each(["Trips/Gone.md", "Trips/Gone.pdf"])(
    "hidden_and_missing_take_the_same_steps: %s",
    async (address) => {
      const steps = async (hides: boolean) => {
        const { ui, el, calls, server, unmount } = open(address);
        if (hides) {
          const name = address.replace("Trips/", "");
          server.files.set(fileId(26), {
            name,
            parent: TRIPS,
            text: "Not for you",
            version: 1,
          });
          server.hidden.add(fileId(26));
        }
        const link = await ui.findByRole("link", { name: "the other" });
        server.log.length = 0;
        const before = el.innerHTML.replace(/c\d+/g, "");
        const seen: string[] = [];
        const watch = new MutationObserver(() => seen.push(el.innerHTML));
        watch.observe(el, {
          childList: true,
          subtree: true,
          attributes: true,
          characterData: true,
        });
        fireEvent.click(link);
        await waitFor(() => {
          expect(calls.toast).toHaveLength(1);
        });
        watch.disconnect();
        expect(el.innerHTML.replace(/c\d+/g, "")).toBe(before);
        const { navigate, openModule, toast } = calls;
        const told = {
          asked: [...server.log],
          seen: seen.length,
          navigate,
          openModule,
          toast,
        };
        await unmount();
        return told;
      };
      const missing = await steps(false);
      expect(await steps(true)).toEqual(missing);
      expect(missing).toMatchObject({ seen: 0, navigate: [], openModule: [] });
      expect(missing.asked.length).toBeGreaterThan(0);
    },
  );

  it("typed_text_is_saved_before_the_page_changes", async () => {
    for (const address of ["Trips/Lake.md", "Trips/Plan.pdf"]) {
      const { ui, server, calls, unmount } = open("x", { reads: false });
      const area = await ui.findByRole("textbox");
      write(area, `New words and [the other](${address})`);
      enter(area, "the other");
      fireEvent.click(
        await ui.findByRole("button", { name: /^Open (?:Lake|Plan\.pdf)$/ }),
      );
      await waitFor(() => {
        expect(calls.navigate.length + calls.openModule.length).toBe(1);
      });
      await waitFor(() => {
        expect(server.files.get(GARDEN)?.text).toContain("New words");
      });
      await unmount();
    }
  });

  it("a_script_stays_as_typed_while_writing", async () => {
    const { ui, el } = open("javascript:alert(1)", { reads: false });
    enter(await ui.findByRole("textbox"), "the other");
    expect(el.textContent).toContain("[the other](javascript:alert(1))");
    expect(ui.queryByRole("button", { name: /^Open (?!a note)/ })).toBeNull();
  });
});
