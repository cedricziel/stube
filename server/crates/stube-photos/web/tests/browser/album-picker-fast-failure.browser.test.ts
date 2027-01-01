import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { mount, unmount } from "svelte";
import { page, userEvent } from "vitest/browser";
import type { ApiAccess } from "@stube/sdk";
import type { AlbumSummary, PickerOutcome } from "../../src/albums.ts";
import { album, json, pageOf } from "../albums-helpers.ts";
import PickerHost from "./PickerHost.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const cleanups: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const active = () => document.activeElement;
const nameOf = (el: Element | null) => (el?.textContent ?? "").trim();
const dialogs = () => Array.from(document.querySelectorAll("dialog[open]"));
const settle = () => new Promise((resolve) => setTimeout(resolve, 80));

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("a create whose add fails at once on %s", (_name, width) => {
  it("fast_failure_after_create_leaves_focus_on_retry_and_retry_adds_to_the_same_album", async () => {
    await page.viewport(width, 844);
    const submits: AlbumSummary[] = [];
    let posts = 0;
    const api: ApiAccess = {
      mediaUrl: (path) => path,
      fetch: (path, init) => {
        const url = new URL(path, location.origin);
        if (url.pathname.endsWith("/albums") && init?.method === "POST") {
          posts += 1;
          return Promise.resolve(
            json(
              {
                ...album(9, { title: "Holiday" }),
                sort: "manual",
                revision: 1,
              },
              { status: 201 },
            ),
          );
        }
        return Promise.resolve(pageOf([album(1), album(2)]));
      },
    };
    const target = document.createElement("div");
    document.body.append(target);
    const component = mount(PickerHost, {
      target,
      props: {
        api,
        signal: new AbortController().signal,
        // The first add fails in the very task the create answered in, before the New album
        // dialog has finished closing; the retry never answers.
        onsubmit: (chosen: AlbumSummary) => {
          submits.push(chosen);
          return submits.length === 1
            ? Promise.resolve<PickerOutcome>({
                ok: false,
                message: "The photos couldn't be added",
                retry: true,
              })
            : new Promise<PickerOutcome>(() => undefined);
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

    await page.getByRole("button", { name: "New album" }).click();
    await page.getByRole("textbox", { name: "Title" }).fill("Holiday");
    await page.getByRole("button", { name: "Create album" }).click();

    await waitFor(() => {
      expect(nameOf(active())).toBe("Retry");
    });
    await waitFor(() => {
      expect(dialogs()).toHaveLength(1);
    });
    await settle();
    expect(nameOf(active())).toBe("Retry");

    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(submits).toHaveLength(2);
    });
    expect(submits.map((chosen) => chosen.id)).toEqual([
      album(9).id,
      album(9).id,
    ]);
    expect(posts).toBe(1);
  });
});
