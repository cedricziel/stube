import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { mount, unmount } from "svelte";
import { page, userEvent } from "vitest/browser";
import type { ApiAccess } from "@stube/sdk";
import type { AlbumSummary, PickerOutcome } from "../../src/albums.ts";
import { album, json, pageOf, problem } from "../albums-helpers.ts";
import PickerHost from "./PickerHost.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const cleanups: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const made = (n: number, title: string) =>
  json(
    { ...album(n, { title }), sort: "manual", revision: 1 },
    { status: 201 },
  );

interface Options {
  /** How many albums the member has; they are listed 30 at a time. */
  readonly albums?: number;
  readonly height?: number;
  /** Holds each `POST /albums` until `answerCreate` is called for it. */
  readonly gateCreates?: boolean;
  /** Holds each page after the first until `answerPage` is called. */
  readonly gatePages?: boolean;
}

/**
 * A picker opened by a button. Every add is held until `answer(n, outcome)` is called for it, every
 * create too when asked, so a test decides what has happened by the time a late answer arrives.
 */
async function setup(
  width: number,
  { albums = 2, height = 844, ...options }: Options = {},
) {
  await page.viewport(width, height);
  const target = document.createElement("div");
  document.body.append(target);
  const submits: AlbumSummary[] = [];
  const submitGates: ((outcome: PickerOutcome) => void)[] = [];
  const createGates: ((response: Response) => void)[] = [];
  const pageGates: (() => void)[] = [];
  const reads: string[] = [];
  let posts = 0;
  const api: ApiAccess = {
    mediaUrl: (path) => path,
    fetch: (path, init) => {
      const url = new URL(path, location.origin);
      if (url.pathname.endsWith("/albums") && init?.method === "POST") {
        posts += 1;
        const one = posts;
        const reply = made(8 + one, one === 1 ? "Holiday" : "Beach");
        if (!options.gateCreates) return Promise.resolve(reply);
        return new Promise<Response>(
          (resolve) => (createGates[one - 1] = resolve),
        );
      }
      // Nobody shares an album with this member.
      // The sidebar's reads, in the largest pages, are not the ones counted here.
      if (url.searchParams.has("limit"))
        return Promise.resolve(new Response('{"items":[],"next_cursor":null}'));
      if (url.searchParams.get("filter") === "shared")
        return Promise.resolve(pageOf([]));
      reads.push(url.search);
      const cursor = url.searchParams.get("cursor");
      const from = cursor === null ? 0 : Number(cursor);
      const items = Array.from(
        { length: Math.min(30, albums - from) },
        (_, n) => album(from + n + 1),
      );
      const next = from + 30 < albums ? String(from + 30) : null;
      const reply = Promise.resolve(pageOf(items, next));
      if (cursor === null || !options.gatePages) return reply;
      return new Promise<Response>((resolve) => {
        pageGates.push(() => {
          void reply.then(resolve);
        });
      });
    },
  };
  const component = mount(PickerHost, {
    target,
    props: {
      api,
      signal: new AbortController().signal,
      onsubmit: (chosen: AlbumSummary) => {
        submits.push(chosen);
        return new Promise<PickerOutcome>(
          (resolve) => (submitGates[submits.length - 1] = resolve),
        );
      },
    },
  });
  cleanups.push(() => {
    void unmount(component);
  });
  const [opener, parentClose] = Array.from(target.querySelectorAll("button"));
  if (!opener || !parentClose) throw new Error("no host buttons");
  return {
    opener,
    submits,
    reads,
    posts: () => posts,
    parentClose: () => {
      parentClose.click();
    },
    answer: (n: number, outcome: PickerOutcome) => {
      submitGates[n - 1]?.(outcome);
    },
    answerCreate: (n: number, response: Response) => {
      createGates[n - 1]?.(response);
    },
    answerPage: () => {
      pageGates.shift()?.();
    },
  };
}

const dialogs = () => Array.from(document.querySelectorAll("dialog[open]"));
const picker = (): HTMLElement => {
  const found = dialogs().find(
    (dialog) => dialog.querySelector("h2")?.textContent === "Add to album",
  );
  if (!(found instanceof HTMLElement))
    throw new Error("the picker is not open");
  return found;
};
const active = () => document.activeElement;
const nameOf = (el: Element | null): string =>
  (el?.closest("label")?.textContent ?? el?.textContent ?? "").trim();
const addButton = () => document.querySelector<HTMLElement>("[data-add]");
const radios = () =>
  Array.from(
    document.querySelectorAll<HTMLInputElement>('input[type="radio"]'),
  );
const settle = () => new Promise((resolve) => setTimeout(resolve, 60));
const alertText = () =>
  document.querySelector("dialog[open] [role=alert]")?.textContent.trim();

async function openWithKeyboard(opener: HTMLElement) {
  opener.focus();
  await userEvent.keyboard("{Enter}");
  await waitFor(() => {
    expect(radios().length).toBeGreaterThan(0);
  });
}

/** The page behind closes the picker; it is closed once the dialog's own `close` event has run. */
async function closeFromParent(opener: HTMLElement, close: () => void) {
  const dialog = picker();
  const closed = new Promise<void>((resolve) => {
    dialog.addEventListener("close", () => {
      resolve();
    });
  });
  close();
  await closed;
  await waitFor(() => {
    expect(dialogs()).toHaveLength(0);
    expect(active()).toBe(opener);
  });
}

/** Shift+Tab from the first action enters the radio group at its last radio. */
async function enterGroup() {
  await tabTo(() => active()?.getAttribute("type") === "radio", {
    back: true,
    limit: 3,
  });
}

async function tabTo(done: () => boolean, { back = false, limit = 12 } = {}) {
  for (let step = 0; step < limit && !done(); step += 1) {
    await userEvent.keyboard(back ? "{Shift>}{Tab}{/Shift}" : "{Tab}");
    expect(picker().contains(active())).toBe(true);
  }
  expect(done()).toBe(true);
}

/** Chooses Album 1 and activates Add, all by keyboard; the add is then pending. */
async function startAdd(opener: HTMLElement, submits: readonly unknown[]) {
  await openWithKeyboard(opener);
  await enterGroup();
  await userEvent.keyboard("{ArrowUp}");
  await tabTo(() => active() === addButton());
  await userEvent.keyboard("{Enter}");
  await waitFor(() => {
    expect(submits).toHaveLength(1);
  });
  expect(addButton()?.getAttribute("aria-busy")).toBe("true");
}

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("album picker on %s", (_name, width) => {
  describe.each([
    ["Enter", "{Enter}"],
    ["Space", " "],
  ])("by keyboard alone, activating Add with %s", (_key, press) => {
    it("choose_tab_to_add_and_return_focus_to_the_opener", async () => {
      const { opener, submits, answer } = await setup(width);
      await openWithKeyboard(opener);
      // The dialog took focus while the albums were loading, so it is on its first action.
      expect(nameOf(active())).toBe("New album");
      await enterGroup();
      expect(nameOf(active())).toContain("Album 2");
      await userEvent.keyboard("{ArrowUp}");
      expect(nameOf(active())).toContain("Album 1");
      await userEvent.keyboard("{ArrowDown}");
      expect(nameOf(active())).toContain("Album 2");
      expect(radios().find((radio) => radio.checked)).toBe(active());

      await tabTo(() => active() === addButton());
      await userEvent.keyboard(press);

      await waitFor(() => {
        expect(submits).toHaveLength(1);
      });
      expect(addButton()?.getAttribute("aria-busy")).toBe("true");
      expect(picker().contains(active())).toBe(true);
      answer(1, { ok: true });
      await waitFor(() => {
        expect(dialogs()).toHaveLength(0);
      });
      expect(submits[0]?.id).toBe(album(2).id);
      expect(active()).toBe(opener);
    });
  });

  it("enter_on_a_radio_submits_nothing_in_chromium_and_keeps_focus", async () => {
    const { opener, submits } = await setup(width);
    await openWithKeyboard(opener);
    await enterGroup();
    await userEvent.keyboard("{ArrowUp}");
    const radio = active();

    await userEvent.keyboard("{Enter}");
    await settle();

    expect(submits).toHaveLength(0);
    expect(active()).toBe(radio);
  });

  it("a_submit_from_a_focused_radio_keeps_focus_there_and_a_failure_lands_on_retry", async () => {
    const { opener, submits, answer } = await setup(width);
    await openWithKeyboard(opener);
    await enterGroup();
    await userEvent.keyboard("{ArrowUp}");
    const radio = active();

    // What a browser that submits on Enter in a radio group does.
    picker().querySelector("form")?.requestSubmit();

    await waitFor(() => {
      expect(submits).toHaveLength(1);
    });
    // A browser takes focus from a control that is disabled at its next frame, not at once.
    await settle();
    expect(active()).toBe(radio);
    expect(picker().querySelector("form")?.getAttribute("aria-busy")).toBe(
      "true",
    );
    await userEvent.keyboard("{ArrowDown}");
    expect(radios().find((candidate) => candidate.checked)).toBe(radio);
    answer(1, {
      ok: false,
      message: "The photos couldn't be added",
      retry: true,
    });
    await waitFor(() => {
      expect(alertText()).toBe("The photos couldn't be added");
    });
    await waitFor(() => {
      expect(nameOf(active())).toBe("Retry");
    });
  });

  it("escape_pressed_twice_while_adding_keeps_the_picker_until_the_answer", async () => {
    const { opener, submits, answer } = await setup(width);
    await startAdd(opener, submits);
    // Before any Escape the add is held: the picker is busy and nothing has answered.
    expect(addButton()?.getAttribute("aria-busy")).toBe("true");
    expect(picker().querySelector("form")?.getAttribute("aria-busy")).toBe(
      "true",
    );
    expect(dialogs()).toHaveLength(1);

    await userEvent.keyboard("{Escape}{Escape}");
    await settle();

    expect(dialogs()).toHaveLength(1);
    expect(addButton()?.getAttribute("aria-busy")).toBe("true");
    answer(1, { ok: true });
    await waitFor(() => {
      expect(dialogs()).toHaveLength(0);
    });
    await waitFor(() => {
      expect(active()).toBe(opener);
    });
    expect(submits).toHaveLength(1);
  });

  it("escape_closes_the_picker_when_nothing_is_pending", async () => {
    const { opener, submits } = await setup(width);
    await openWithKeyboard(opener);

    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(dialogs()).toHaveLength(0);
    });
    await waitFor(() => {
      expect(active()).toBe(opener);
    });
    expect(submits).toHaveLength(0);
  });

  for (const [late, outcome] of [
    ["success", { ok: true }],
    ["refresh", { ok: false, message: "Gone", refresh: true }],
  ] as const) {
    it(`a_late_${late}_after_the_parent_closed_and_reopened_it_changes_nothing`, async () => {
      const { opener, submits, reads, parentClose, answer } =
        await setup(width);
      await startAdd(opener, submits);
      await closeFromParent(opener, parentClose);
      await openWithKeyboard(opener);
      const before = {
        reads: reads.length,
        focus: active(),
        dialogs: dialogs().length,
      };

      answer(1, outcome);
      await settle();

      expect(dialogs()).toHaveLength(before.dialogs);
      expect(reads).toHaveLength(before.reads);
      expect(active()).toBe(before.focus);
      expect(alertText()).toBe("");
    });
  }

  describe("paging", () => {
    it("the_last_page_hands_focus_to_the_first_new_album_only_while_the_button_holds_it", async () => {
      const { opener, answerPage } = await setup(width, {
        albums: 35,
        gatePages: true,
      });
      await openWithKeyboard(opener);
      await waitFor(() => {
        expect(radios()).toHaveLength(30);
      });
      await tabTo(() => nameOf(active()) === "Show more albums", {
        back: true,
      });

      await userEvent.keyboard("{Enter}");
      // The page is still on its way and the button, busy, still holds focus.
      expect(nameOf(active())).toBe("Show more albums");
      expect(active()?.getAttribute("aria-busy")).toBe("true");
      answerPage();

      await waitFor(() => {
        expect(radios()).toHaveLength(35);
      });
      await waitFor(() => {
        expect(active()).toBe(radios()[30]);
      });
    });

    it("a_page_that_arrives_after_focus_moved_away_does_not_take_it_back", async () => {
      const { opener, answerPage } = await setup(width, {
        albums: 35,
        gatePages: true,
      });
      await openWithKeyboard(opener);
      await waitFor(() => {
        expect(radios()).toHaveLength(30);
      });
      await tabTo(() => nameOf(active()) === "Show more albums", {
        back: true,
      });
      await userEvent.keyboard("{Enter}");
      await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
      const moved = active();
      expect(moved?.getAttribute("type")).toBe("radio");
      expect(radios()).toHaveLength(30);

      answerPage();
      await waitFor(() => {
        expect(radios()).toHaveLength(35);
      });
      await settle();

      expect(active()).toBe(moved);
    });
  });

  describe("a new album from the picker", () => {
    const fill = async (title: string) => {
      await page.getByRole("button", { name: "New album" }).click();
      await page.getByRole("textbox", { name: "Title" }).fill(title);
      await page.getByRole("button", { name: "Create album" }).click();
    };

    it("create_then_add_success_closes_and_returns_focus_to_the_opener", async () => {
      const { opener, submits, posts, answer } = await setup(width);
      await openWithKeyboard(opener);

      await fill("Holiday");

      await waitFor(() => {
        expect(submits).toHaveLength(1);
      });
      expect(picker().contains(active())).toBe(true);
      answer(1, { ok: true });
      await waitFor(() => {
        expect(dialogs()).toHaveLength(0);
      });
      expect(active()).toBe(opener);
      expect(posts()).toBe(1);
      expect(submits[0]?.id).toBe(album(9).id);
    });

    it("create_then_add_failure_keeps_focus_and_retries_without_recreating", async () => {
      const { opener, submits, posts, answer } = await setup(width);
      await openWithKeyboard(opener);
      await fill("Holiday");
      await waitFor(() => {
        expect(submits).toHaveLength(1);
      });
      // The New album dialog has closed and handed focus to the album it made.
      await waitFor(() => {
        expect(dialogs()).toHaveLength(1);
        expect(nameOf(active())).toContain("Holiday");
      });

      answer(1, {
        ok: false,
        message: "The photos couldn't be added",
        retry: true,
      });

      await waitFor(() => {
        expect(nameOf(active())).toBe("Retry");
      });
      await userEvent.keyboard("{Enter}");
      await waitFor(() => {
        expect(submits).toHaveLength(2);
      });
      expect(submits.map((chosen) => chosen.id)).toEqual([
        album(9).id,
        album(9).id,
      ]);
      expect(posts()).toBe(1);
    });

    it("escape_in_the_new_album_dialog_closes_only_that_dialog_and_focus_returns_to_new_album", async () => {
      const { opener } = await setup(width);
      await openWithKeyboard(opener);

      await page.getByRole("button", { name: "New album" }).click();
      await page.getByRole("textbox", { name: "Title" }).fill("");
      await userEvent.keyboard("{Escape}");

      await waitFor(() => {
        expect(dialogs()).toHaveLength(1);
      });
      expect(nameOf(active())).toBe("New album");
    });

    it("a_failed_create_leaves_the_picker_usable_and_shows_its_message", async () => {
      const { opener, submits, answerCreate } = await setup(width, {
        gateCreates: true,
      });
      await openWithKeyboard(opener);
      await fill("Holiday");
      answerCreate(1, problem("Albums are down", 500));

      await expect
        .element(page.getByText("The album could not be created. Try again."))
        .toBeVisible();
      await userEvent.keyboard("{Escape}");

      await waitFor(() => {
        expect(dialogs()).toHaveLength(1);
      });
      expect(nameOf(active())).toBe("New album");
      expect(submits).toHaveLength(0);
      expect(radios()).toHaveLength(2);
    });

    it("closing_the_picker_with_new_album_open_returns_focus_to_the_opener", async () => {
      const { opener, parentClose } = await setup(width);
      await openWithKeyboard(opener);
      await page.getByRole("button", { name: "New album" }).click();
      await expect
        .element(page.getByRole("textbox", { name: "Title" }))
        .toBeVisible();

      parentClose();

      await waitFor(() => {
        expect(dialogs()).toHaveLength(0);
      });
      await waitFor(() => {
        expect(active()).toBe(opener);
      });
    });

    for (const late of ["success", "failure"] as const) {
      it(`overlapping_create_after_reopen_${late === "success" ? "only_the_second_completes" : "late_failure_does_not_reach_the_second"}`, async () => {
        const { opener, submits, posts, parentClose, answer, answerCreate } =
          await setup(width, {
            gateCreates: true,
          });
        await openWithKeyboard(opener);
        await fill("Holiday");
        await waitFor(() => {
          expect(posts()).toBe(1);
        });
        await closeFromParent(opener, parentClose);
        await openWithKeyboard(opener);
        await fill("Beach");
        await waitFor(() => {
          expect(posts()).toBe(2);
        });
        const second = document.querySelector("dialog[open]:last-of-type");
        const before = { dialogs: dialogs().length, focus: active() };

        answerCreate(
          1,
          late === "success" ? made(9, "Holiday") : problem("Down", 500),
        );
        await settle();

        expect(submits).toHaveLength(0);
        expect(dialogs()).toHaveLength(before.dialogs);
        expect(active()).toBe(before.focus);
        expect(alertText()).toBe("");
        expect(document.querySelector("dialog[open]:last-of-type")).toBe(
          second,
        );
        expect(page.getByRole("textbox", { name: "Title" })).toBeDefined();

        answerCreate(2, made(10, "Beach"));
        await waitFor(() => {
          expect(submits).toHaveLength(1);
        });
        expect(submits[0]?.id).toBe(album(10).id);
        answer(1, { ok: true });
        await waitFor(() => {
          expect(dialogs()).toHaveLength(0);
        });
        expect(active()).toBe(opener);
        expect(posts()).toBe(2);
        expect(submits).toHaveLength(1);
      });
    }
  });
});

describe("album picker on a short phone", () => {
  it("every_album_and_action_can_be_reached_by_keyboard_and_stays_in_view", async () => {
    const { opener } = await setup(414, { albums: 45, height: 480 });
    await openWithKeyboard(opener);
    await waitFor(() => {
      expect(radios()).toHaveLength(30);
    });
    const inView = (el: Element | null): boolean => {
      const box = el?.getBoundingClientRect();
      return (
        box !== undefined && box.top >= 0 && box.bottom <= window.innerHeight
      );
    };
    const dialog = picker();
    const seen = new Set<string>();

    await enterGroup();
    await userEvent.keyboard(" ");
    for (let step = 0; step < 29; step += 1) {
      await userEvent.keyboard("{ArrowUp}");
      expect(inView(active())).toBe(true);
    }
    expect(nameOf(active())).toContain("Album 1");
    for (let step = 0; step < 12; step += 1) {
      await userEvent.keyboard("{Tab}");
      seen.add(nameOf(active()));
      expect(dialog.contains(active())).toBe(true);
      expect(inView(active())).toBe(true);
    }

    for (const name of ["Show more albums", "New album", "Cancel", "Add"])
      expect(seen.has(name)).toBe(true);
    expect(inView(addButton())).toBe(true);
  });
});
