import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { mount, unmount } from "svelte";
import { page, userEvent } from "vitest/browser";
import type { ApiAccess } from "@stube/sdk";
import type { AlbumSummary, PickerOutcome } from "../../src/albums.ts";
import { album, json, pageOf, problem } from "../albums-helpers.ts";
import NewAlbumHost from "./NewAlbumHost.svelte";
import PickerHost from "./PickerHost.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const cleanups: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const made = () =>
  json(
    { ...album(9, { title: "Holiday" }), sort: "manual", revision: 1 },
    { status: 201 },
  );
const dialogs = () => Array.from(document.querySelectorAll("dialog[open]"));
const titled = (title: string) =>
  dialogs().find((dialog) => dialog.querySelector("h2")?.textContent === title);
const active = () => document.activeElement;
const nameOf = (el: Element | null) =>
  (el?.closest("label")?.textContent ?? el?.textContent ?? "").trim();
const settle = () => new Promise((resolve) => setTimeout(resolve, 60));
const alertText = (title: string) =>
  titled(title)?.querySelector("[role=alert]")?.textContent.trim();

/** An api whose `POST /albums` is held until `answer` is called, over two albums. */
function server() {
  let release: (response: Response) => void = () => undefined;
  let posts = 0;
  const api: ApiAccess = {
    mediaUrl: (path) => path,
    fetch: (path, init) => {
      const url = new URL(path, location.origin);
      if (url.pathname.endsWith("/albums") && init?.method === "POST") {
        posts += 1;
        return new Promise<Response>((resolve) => (release = resolve));
      }
      return Promise.resolve(pageOf([album(1), album(2)]));
    },
  };
  return {
    api,
    posts: () => posts,
    answer: (response: Response) => {
      release(response);
    },
  };
}

async function create(title: string) {
  await page.getByRole("button", { name: "New album" }).click();
  await page.getByRole("textbox", { name: "Title" }).fill(title);
  await page.getByRole("button", { name: "Create album" }).click();
  await waitFor(() => {
    expect(
      titled("New album")
        ?.querySelector("button[type=submit]")
        ?.getAttribute("aria-busy"),
    ).toBe("true");
  });
}

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("creating an album on %s", (_name, width) => {
  async function standalone() {
    await page.viewport(width, 844);
    const { api, posts, answer } = server();
    const events: string[] = [];
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(NewAlbumHost, {
      target,
      props: {
        api,
        signal: new AbortController().signal,
        oncreated: () => events.push("created"),
        onfocus: () => events.push("focus"),
        onfailed: () => events.push("failed"),
      },
    });
    cleanups.push(() => {
      void unmount(component);
    });
    return { events, posts, answer };
  }

  it("standalone_escape_twice_while_creating_keeps_the_dialog_until_the_album_is_made", async () => {
    const { events, posts, answer } = await standalone();
    await create("Holiday");
    expect(posts()).toBe(1);

    await userEvent.keyboard("{Escape}{Escape}");
    await settle();

    expect(titled("New album")).toBeDefined();
    answer(made());
    await waitFor(() => {
      expect(dialogs()).toHaveLength(0);
    });
    await waitFor(() => {
      expect(events).toEqual(["created", "focus"]);
    });
  });

  it("standalone_failure_while_escape_was_pressed_shows_the_message_in_the_dialog", async () => {
    const { events, answer } = await standalone();
    await create("Holiday");

    await userEvent.keyboard("{Escape}{Escape}");
    answer(problem("Albums are down", 500));

    await waitFor(() => {
      expect(alertText("New album")).toContain("could not be created");
    });
    expect(titled("New album")).toBeDefined();
    expect(events).toEqual([]);
  });

  it("standalone_escape_closes_the_dialog_when_nothing_is_pending", async () => {
    const { events } = await standalone();
    await page.getByRole("button", { name: "New album" }).click();
    await expect
      .element(page.getByRole("textbox", { name: "Title" }))
      .toBeVisible();

    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(dialogs()).toHaveLength(0);
    });
    expect(events).toEqual([]);
  });

  describe("nested in the picker", () => {
    async function nested() {
      await page.viewport(width, 844);
      const { api, posts, answer } = server();
      const submits: AlbumSummary[] = [];
      const target = document.createElement("div");
      document.body.append(target);
      const component = mount(PickerHost, {
        target,
        props: {
          api,
          signal: new AbortController().signal,
          onsubmit: (chosen: AlbumSummary) => {
            submits.push(chosen);
            return new Promise<PickerOutcome>(() => undefined);
          },
        },
      });
      cleanups.push(() => {
        void unmount(component);
      });
      const opener = target.querySelector("button");
      if (!opener) throw new Error("no opener");
      opener.focus();
      await userEvent.keyboard("{Enter}");
      await expect
        .element(page.getByRole("radio", { name: /Album 1/ }))
        .toBeVisible();
      return { opener, submits, posts, answer };
    }
    const checked = () =>
      Array.from(
        document.querySelectorAll<HTMLInputElement>('input[type="radio"]'),
      )
        .filter((radio) => radio.checked)
        .map((radio) => nameOf(radio));
    const picked = async (name: RegExp) => {
      await page.getByRole("radio", { name }).click();
    };
    const picker = () => titled("Add to album");

    it("escape_twice_in_the_nested_dialog_keeps_it_and_success_adds_once_to_the_new_album", async () => {
      const { submits, answer } = await nested();
      await create("Holiday");

      await userEvent.keyboard("{Escape}{Escape}");
      await settle();

      expect(titled("New album")).toBeDefined();
      expect(submits).toHaveLength(0);
      answer(made());
      await waitFor(() => {
        expect(submits).toHaveLength(1);
      });
      expect(submits[0]?.id).toBe(album(9).id);
      await waitFor(() => {
        expect(dialogs()).toHaveLength(1);
        expect(nameOf(active())).toContain("Holiday");
      });
    });

    it("escape_twice_in_the_nested_dialog_then_a_failure_adds_nothing_and_changes_nothing", async () => {
      const { submits, answer } = await nested();
      await picked(/Album 2/);
      await create("Holiday");

      await userEvent.keyboard("{Escape}{Escape}");
      answer(problem("Albums are down", 500));

      await waitFor(() => {
        expect(alertText("New album")).toContain("could not be created");
      });
      expect(titled("New album")).toBeDefined();
      expect(submits).toHaveLength(0);
      expect(checked()).toEqual([expect.stringContaining("Album 2")]);
      expect(alertText("Add to album") ?? "").toBe("");
    });

    for (const [outcome, reply] of [
      ["success", made],
      ["failure", () => problem("Albums are down", 500)],
    ] as const) {
      it(`a_forced_close_of_the_nested_dialog_alone_then_a_late_${outcome}_changes_nothing_in_the_picker`, async () => {
        const { submits, answer } = await nested();
        await picked(/Album 1/);
        await create("Holiday");
        (titled("New album") as HTMLDialogElement).close();
        await waitFor(() => {
          expect(titled("New album")).toBeUndefined();
        });
        await picked(/Album 2/);

        answer(reply());
        await settle();

        expect(submits).toHaveLength(0);
        expect(checked()).toEqual([expect.stringContaining("Album 2")]);
        expect(alertText("Add to album") ?? "").toBe("");
        expect(picker()).toBeDefined();
      });
    }
  });
});
