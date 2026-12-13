import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { mount, unmount } from "svelte";
import { page, userEvent } from "vitest/browser";
import type { ApiAccess } from "@stube/sdk";
import type { PickerOutcome } from "../../src/albums.ts";
import PickerHost from "./PickerHost.svelte";
import type { AlbumSummary } from "../../src/albums.ts";
import { album, json, pageOf } from "../albums-helpers.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const cleanups: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** A picker over two albums, opened by a button, whose add answers when `finish` is called. */
async function setup(width: number) {
  await page.viewport(width, 844);
  const target = document.createElement("div");
  document.body.append(target);
  let release: (outcome: PickerOutcome) => void = () => undefined;
  const added: string[] = [];
  const api: ApiAccess = {
    mediaUrl: (path) => path,
    fetch: (path, init) => {
      const url = new URL(path, location.origin);
      if (url.pathname.endsWith("/albums") && init?.method === "POST") {
        return Promise.resolve(
          json({ ...album(9, { title: "Holiday" }), sort: "manual", revision: 1 }, { status: 201 }),
        );
      }
      return Promise.resolve(pageOf([album(1), album(2)]));
    },
  };
  const component = mount(PickerHost, {
    target,
    props: {
      api,
      signal: new AbortController().signal,
      onsubmit: (chosen: AlbumSummary) => {
        added.push(chosen.id);
        return new Promise<PickerOutcome>((resolve) => (release = resolve));
      },
    },
  });
  cleanups.push(() => {
    void unmount(component);
  });
  const opener = target.querySelector("button");
  if (!opener) throw new Error("no opener");
  return { opener, added, finish: (outcome: PickerOutcome) => {
      release(outcome);
    },
  };
}

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("album picker on %s", (_name, width) => {
  it("choose_with_the_keyboard_escape_is_refused_while_adding_and_focus_returns_to_the_opener", async () => {
    const { opener, added, finish } = await setup(width);
    opener.focus();
    await userEvent.keyboard("{Enter}");
    const first = page.getByRole("radio", { name: /Album 1/ });
    await expect.element(first).toBeVisible();
    // The dialog took focus while the albums were loading, so it is on its first action.
    expect(document.activeElement?.textContent.trim()).toBe("New album");
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    // Shift+Tab enters an unchosen radio group at its last radio; arrows then walk the group.
    expect(document.activeElement?.closest("label")?.textContent).toContain("Album 2");
    await userEvent.keyboard("{ArrowUp}");
    expect(
      document.querySelector<HTMLInputElement>('input[type="radio"]:checked')?.closest("label")
        ?.textContent,
    ).toContain("Album 1");
    await userEvent.keyboard("{ArrowDown}");
    const second = document.querySelector<HTMLInputElement>('input[type="radio"]:checked');
    expect(second?.closest("label")?.textContent).toContain("Album 2");

    await page.getByRole("button", { name: "Add", exact: true }).click();
    await userEvent.keyboard("{Escape}");
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector("dialog[open]")).not.toBeNull();

    finish({ ok: true });
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    expect(added).toEqual([album(2).id]);
    expect(document.activeElement).toBe(opener);
  });

  it("escape_in_new_album_closes_only_that_dialog_and_focus_returns_to_new_album", async () => {
    const { opener } = await setup(width);
    opener.focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByRole("radio", { name: /Album 1/ })).toBeVisible();

    await page.getByRole("button", { name: "New album" }).click();
    await expect.element(page.getByRole("textbox", { name: "Title" })).toBeVisible();
    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(document.querySelectorAll("dialog[open]")).toHaveLength(1);
    });
    expect(document.activeElement?.textContent.trim()).toBe("New album");
    await expect.element(page.getByRole("dialog", { name: "Add to album" })).toBeVisible();
  });
});
