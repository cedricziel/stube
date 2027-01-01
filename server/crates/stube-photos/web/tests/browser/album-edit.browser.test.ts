import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

// The page and its dialog load when they are opened, which a busy machine does slowly.
beforeAll(async () => {
  await Promise.all([
    import("../../src/AlbumDetail.svelte"),
    import("../../src/EditAlbumDialog.svelte"),
  ]);
});
import { editButton, editOpener, pressEdit } from "./album-head.ts";

const ID = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const UUID = "00000000-0000-7000-8000-000000000001";

const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
    ...init,
  });
const stale = () =>
  new Response(
    JSON.stringify({
      type: "urn:stube:problem:precondition-failed",
      title: "Precondition failed",
      status: 412,
    }),
    { status: 412, headers: { "content-type": "application/problem+json" } },
  );

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

interface Sent {
  readonly ifMatch: string | null;
  readonly key: string | null;
  readonly raw: string;
}

const problem = (status: number, type: string, errors: unknown[] = []) =>
  new Response(JSON.stringify({ type, title: "Refused", status, errors }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

/**
 * The album's screen at this width, over a server that holds `If-Match` against its revision.
 * While `hold` is set, a PATCH waits for `release()` before it is answered; `fail` answers a PATCH
 * instead of the server, `count` being the number of PATCHes so far.
 */
async function openAt(width: number, title = "Album 1") {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(ID)}`,
  });
  const state = { title, description: "By the sea", revision: 1 };
  const patches: Sent[] = [];
  const control: {
    hold: boolean;
    release: () => void;
    fail?: (count: number) => Response | undefined;
  } = { hold: false, release: () => undefined };
  const read = () => ({
    id: ID,
    ...state,
    cover: null,
    sort: "taken_desc",
    role: "owner",
    updated_at: "2026-07-12T10:00:00Z",
  });
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname.endsWith("/assets") && init?.method === "POST") {
      // An add to the album is a change of the album: its revision moves, its words stay.
      state.revision += 1;
      return Promise.resolve(json({ added: 1 }));
    }
    if (url.pathname.endsWith("/assets"))
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname.endsWith(UUID)) {
      if (init?.method !== "PATCH") return Promise.resolve(json(read()));
      const headers = new Headers(init.headers);
      const sent = {
        ifMatch: headers.get("if-match"),
        key: headers.get("idempotency-key"),
        raw: typeof init.body === "string" ? init.body : "",
      };
      patches.push(sent);
      const failed = control.fail?.(patches.length);
      if (failed) return Promise.resolve(failed);
      const answer = () => {
        if (sent.ifMatch !== `"${String(state.revision)}"`) return stale();
        Object.assign(state, JSON.parse(sent.raw) as object);
        state.revision += 1;
        return json(read());
      };
      if (!control.hold) return Promise.resolve(answer());
      return new Promise<Response>((resolve) => {
        control.release = () => {
          resolve(answer());
        };
      });
    }
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, state, patches, control, unmount: () => void handle.unmount() };
}

const titleField = () => page.getByRole("textbox", { name: "Title" });
const dialogEl = () =>
  document.querySelector<HTMLDialogElement>("dialog[open]");
const heading = () => document.querySelector<HTMLElement>("h1");
const alertText = () =>
  dialogEl()?.querySelector("[role=alert]")?.textContent.trim();
const settle = () => new Promise((resolve) => setTimeout(resolve, 80));
const focusedName = () => {
  const el = document.activeElement;
  const label =
    el instanceof HTMLInputElement ? el.labels?.[0]?.textContent : undefined;
  return (
    label ??
    el?.getAttribute("aria-label") ??
    el?.textContent ??
    ""
  ).trim();
};
const inDialog = () => dialogEl()?.contains(document.activeElement) === true;
const valueOf = (name: string) =>
  (page.getByRole("textbox", { name }).element() as HTMLInputElement).value;

async function ready() {
  await waitFor(
    () => {
      expect(() => editButton().element()).not.toThrow();
    },
    { timeout: 10_000 },
  );
}

async function openDialog() {
  await ready();
  await pressEdit();
  await waitFor(() => {
    expect(dialogEl()).not.toBeNull();
  });
}

const closed = () =>
  waitFor(() => {
    expect(dialogEl()).toBeNull();
  });

describe.each([
  ["desktop", 1280],
  ["phone", 414],
  ["narrow phone", 320],
])("Edit album on %s", (_name, width) => {
  it("opening_moves_focus_in_tab_walks_the_controls_and_every_one_is_on_screen", async () => {
    await openAt(width);
    await openDialog();

    expect(inDialog()).toBe(true);
    for (const control of dialogEl()?.querySelectorAll("input, button") ?? []) {
      const box = control.getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(width);
      expect(box.bottom).toBeLessThanOrEqual(844);
    }
    // Nothing in the dialog is hidden behind its own scroll.
    expect(dialogEl()?.scrollWidth).toBeLessThanOrEqual(
      dialogEl()?.clientWidth ?? 0,
    );
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    await titleField().click();
    const walked: string[] = [];
    for (let step = 0; step < 4; step += 1) {
      await userEvent.tab();
      walked.push(focusedName());
    }
    // The select is read by what it shows: the sort the album has.
    expect(walked).toEqual([
      "Description",
      "Newest taken first",
      "Cancel",
      "Save",
    ]);
  });

  it("enter_saves_with_the_revision_and_a_key_and_focus_returns_to_the_edit_control", async () => {
    const { patches } = await openAt(width);
    await openDialog();

    await titleField().fill("  Alps ");
    await userEvent.keyboard("{Enter}");

    await closed();
    expect(patches).toHaveLength(1);
    expect(patches[0]?.ifMatch).toBe('"1"');
    expect(patches[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(patches[0]?.raw).toBe('{"title":"Alps"}');
    expect(heading()?.textContent).toBe("Alps");
    expect(focusedName()).toBe(editOpener(width));
  });

  it("escape_closes_an_idle_dialog_sends_nothing_and_returns_focus", async () => {
    const { patches } = await openAt(width);
    await openDialog();
    await titleField().fill("Typed but not saved");

    await userEvent.keyboard("{Escape}");

    await closed();
    expect(patches).toHaveLength(0);
    expect(heading()?.textContent).toBe("Album 1");
    expect(focusedName()).toBe(editOpener(width));
  });

  it("escape_and_cancel_are_refused_while_a_save_is_pending", async () => {
    const { patches, control, state } = await openAt(width);
    control.hold = true;
    await openDialog();
    await titleField().fill("Alps");
    await page.getByRole("button", { name: "Save" }).click();
    await waitFor(() => {
      expect(patches).toHaveLength(1);
    });

    await userEvent.keyboard("{Escape}{Escape}");
    await settle();
    // A real pointer press on the disabled Cancel, forced past the locator's own checks.
    await page.getByRole("button", { name: "Cancel" }).click({ force: true });
    await settle();

    expect(dialogEl()).not.toBeNull();
    expect(inDialog()).toBe(true);
    expect(patches).toHaveLength(1);
    const cancel = page
      .getByRole("button", { name: "Cancel" })
      .element() as HTMLButtonElement;
    expect(cancel.disabled).toBe(true);
    control.release();
    await closed();
    expect(state.title).toBe("Alps");
    expect(heading()?.textContent).toBe("Alps");
    expect(patches).toHaveLength(1);
  });

  it("a_blank_title_sends_nothing_and_focus_goes_to_the_field", async () => {
    const { patches } = await openAt(width);
    await openDialog();
    await titleField().fill("   ");

    await page.getByRole("button", { name: "Save" }).click();

    await waitFor(() => {
      expect(focusedName()).toBe("Title");
    });
    expect(dialogEl()?.textContent).toContain("Enter a title");
    expect(patches).toHaveLength(0);
  });

  it("a_refused_field_puts_focus_in_it_and_the_next_save_is_a_new_request", async () => {
    const { patches, control } = await openAt(width);
    control.fail = (count) =>
      count === 1
        ? problem(400, "urn:stube:problem:validation", [
            { pointer: "/description", detail: "At most 2000 characters" },
          ])
        : undefined;
    await openDialog();
    await page.getByRole("textbox", { name: "Description" }).fill("Snow");

    await page.getByRole("button", { name: "Save" }).click();

    await waitFor(() => {
      expect(focusedName()).toBe("Description");
    });
    expect(dialogEl()?.textContent).toContain("At most 2000 characters");
    await userEvent.keyboard("{Enter}");
    await closed();
    // A refusal that was stored ends the key: the same draft is a new request.
    expect(patches).toHaveLength(2);
    expect(patches[1]?.raw).toBe(patches[0]?.raw);
    expect(patches[1]?.key).not.toBe(patches[0]?.key);
  });

  it("a_retry_after_a_5xx_sends_the_same_key_and_the_same_bytes", async () => {
    const { patches, control } = await openAt(width);
    control.fail = (count) =>
      count === 1 ? problem(503, "urn:stube:problem:unavailable") : undefined;
    await openDialog();
    await titleField().fill("Alps");
    await page.getByRole("textbox", { name: "Description" }).fill("Snow");

    await page.getByRole("button", { name: "Save" }).click();
    await waitFor(() => {
      expect(alertText()).toContain("couldn't be saved");
    });
    await page.getByRole("button", { name: "Save" }).click();
    await closed();

    expect(patches).toHaveLength(2);
    expect(patches[0]?.raw).toBe('{"title":"Alps","description":"Snow"}');
    expect(patches[1]?.raw).toBe(patches[0]?.raw);
    expect(patches[1]?.key).toBe(patches[0]?.key);
    expect(patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"1"']);
  });

  it("after_a_concurrent_description_edit_a_stale_save_is_refused_and_the_draft_takes_the_new_words_it_did_not_touch", async () => {
    const { patches, state } = await openAt(width);
    await openDialog();
    await titleField().fill("B");
    // Another writer changes the description while the dialog is open: revision 2.
    state.description = "D2";
    state.revision = 2;

    await page.getByRole("button", { name: "Save" }).click();

    await waitFor(() => {
      expect(alertText()).toBe("This album changed. Review and save again.");
    });
    await waitFor(() => {
      expect(valueOf("Description")).toBe("D2");
    });
    expect(valueOf("Title")).toBe("B");
    expect(dialogEl()).not.toBeNull();
    await page.getByRole("button", { name: "Save" }).click();
    await closed();
    expect(patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"2"']);
    expect(patches[1]?.raw).toBe('{"title":"B"}');
    expect(patches[1]?.key).not.toBe(patches[0]?.key);
    expect(state.description).toBe("D2");
    expect(heading()?.textContent).toBe("B");
  });

  it("after_a_real_add_a_stale_save_is_refused_without_a_changed_elsewhere_hint_and_the_draft_is_kept", async () => {
    const { ctx, patches, state } = await openAt(width);
    await openDialog();
    await titleField().fill("B");
    await page.getByRole("textbox", { name: "Description" }).fill("My words");
    // A photo is added to the album from elsewhere: revision 2, the same title and description.
    const added = await ctx.api.fetch(`/api/photos/v1/albums/${UUID}/assets`, {
      method: "POST",
      body: "{}",
    });
    expect(added.ok).toBe(true);
    expect(state).toMatchObject({
      title: "Album 1",
      description: "By the sea",
      revision: 2,
    });

    await page.getByRole("button", { name: "Save" }).click();

    await waitFor(() => {
      expect(alertText()).toBe("This album changed. Review and save again.");
    });
    // The album is read again after the refusal, and the draft is taken over it.
    await settle();
    expect(patches).toHaveLength(1);
    expect(valueOf("Title")).toBe("B");
    expect(valueOf("Description")).toBe("My words");
    expect(dialogEl()?.textContent).not.toContain("Changed elsewhere");
    expect(heading()?.textContent).toBe("Album 1");
    await page.getByRole("button", { name: "Save" }).click();
    await closed();
    expect(patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"2"']);
    expect(patches[1]?.raw).toBe('{"title":"B","description":"My words"}');
    expect(patches[1]?.key).not.toBe(patches[0]?.key);
    expect(state).toMatchObject({
      title: "B",
      description: "My words",
      revision: 3,
    });
  });

  it("an_answer_that_comes_after_leaving_the_album_takes_no_focus_and_changes_nothing", async () => {
    const { ctx, patches, control } = await openAt(width);
    control.hold = true;
    await openDialog();
    await titleField().fill("Alps");
    await page.getByRole("button", { name: "Save" }).click();
    await waitFor(() => {
      expect(patches).toHaveLength(1);
    });

    ctx.navigate("/albums");
    await waitFor(() => {
      expect(dialogEl()).toBeNull();
      expect(heading()?.textContent).toBe("Albums");
    });
    await settle();
    const focused = document.activeElement;
    control.release();
    await settle();

    expect(heading()?.textContent).toBe("Albums");
    expect(document.activeElement).toBe(focused);
    expect(document.querySelector("dialog[open]")).toBeNull();
    expect(patches).toHaveLength(1);
  });
});

describe("the album's header row", () => {
  // One word, so only `overflow-wrap` can keep it inside the header.
  const long = "W".repeat(200);

  it.each([1280, 414, 320])(
    "an_unbroken_200_character_title_stays_inside_the_header_at_%ipx",
    async (width) => {
      await openAt(width, long);
      await ready();
      await waitFor(() => {
        expect(heading()?.textContent).toBe(long);
      });

      const title = heading();
      expect(title?.scrollWidth).toBeLessThanOrEqual(title?.clientWidth ?? 0);
      expect(title?.getBoundingClientRect().right).toBeLessThanOrEqual(width);
      const button = editButton().element().getBoundingClientRect();
      expect(button.left).toBeGreaterThanOrEqual(0);
      expect(button.right).toBeLessThanOrEqual(width);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    },
  );

  it("at_320px_back_and_edit_do_not_overlap_and_both_are_on_screen", async () => {
    await openAt(320);
    await ready();

    const back = page
      .getByRole("button", { name: "Back to Albums", exact: true })
      .element()
      .getBoundingClientRect();
    const edit = editButton().element().getBoundingClientRect();

    const apart =
      back.right <= edit.left ||
      edit.right <= back.left ||
      back.bottom <= edit.top ||
      edit.bottom <= back.top;
    expect(apart).toBe(true);
    expect(edit.right).toBeLessThanOrEqual(320);
    expect(back.left).toBeGreaterThanOrEqual(0);
  });
});
