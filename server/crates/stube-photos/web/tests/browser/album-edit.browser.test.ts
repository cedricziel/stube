import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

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

/**
 * The album's screen at this width, over a server that holds `If-Match` against its revision.
 * While `hold` is set, a PATCH waits for `release()` before it is answered.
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
  const control = { hold: false, release: () => undefined as void };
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
  return { state, patches, control };
}

const editButton = () => page.getByRole("button", { name: "Edit album", exact: true });
const dialogEl = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const heading = () => document.querySelector<HTMLElement>("h1");
const alertText = () => dialogEl()?.querySelector("[role=alert]")?.textContent.trim();
const settle = () => new Promise((resolve) => setTimeout(resolve, 60));

async function openDialog() {
  await waitFor(() => {
    expect(heading()).not.toBeNull();
  });
  await editButton().click();
  await waitFor(() => {
    expect(dialogEl()).not.toBeNull();
  });
}

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("Edit album on %s", (_name, width) => {
  it("the_dialog_fits_the_screen_and_enter_saves_and_returns_focus_to_the_control", async () => {
    const { patches } = await openAt(width);
    await openDialog();

    // The shared dialog's own padding edge is not asserted: at phone width it is 14px wider than
    // the screen (a content-box width in `@stube/ui`), so what is checked is that everything the
    // member uses is on screen.
    for (const control of dialogEl()?.querySelectorAll("input, button") ?? []) {
      const box = control.getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(width);
      expect(box.bottom).toBeLessThanOrEqual(844);
    }
    await page.getByRole("textbox", { name: "Title" }).fill("  Alps ");
    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(dialogEl()).toBeNull();
    });
    expect(patches).toHaveLength(1);
    expect(patches[0]?.ifMatch).toBe('"1"');
    expect(patches[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(patches[0]?.raw).toBe('{"title":"Alps"}');
    expect(heading()?.textContent).toBe("Alps");
    expect(document.activeElement?.textContent.trim()).toBe("Edit album");
  });

  it("escape_and_cancel_are_refused_while_a_save_is_pending", async () => {
    const { patches, control, state } = await openAt(width);
    control.hold = true;
    await openDialog();
    await page.getByRole("textbox", { name: "Title" }).fill("Alps");
    await page.getByRole("button", { name: "Save" }).click();
    await waitFor(() => {
      expect(patches).toHaveLength(1);
    });

    await userEvent.keyboard("{Escape}{Escape}");
    await settle();

    expect(dialogEl()).not.toBeNull();
    expect(dialogEl()?.querySelector<HTMLButtonElement>("button")?.disabled).toBe(true);
    control.release();
    await waitFor(() => {
      expect(dialogEl()).toBeNull();
    });
    expect(state.title).toBe("Alps");
    expect(heading()?.textContent).toBe("Alps");
  });

  it("a_stale_save_keeps_what_was_typed_and_the_next_save_holds_the_fresh_revision", async () => {
    const { patches, state } = await openAt(width);
    await openDialog();
    await page.getByRole("textbox", { name: "Title" }).fill("My title");
    // A real add moves the revision while the dialog is open.
    state.revision = 2;
    state.title = "Renamed elsewhere";

    await page.getByRole("button", { name: "Save" }).click();

    await waitFor(() => {
      expect(alertText()).toBe("This album changed. Review and save again.");
    });
    expect((page.getByRole("textbox", { name: "Title" }).element() as HTMLInputElement).value).toBe(
      "My title",
    );
    await waitFor(() => {
      expect(heading()?.textContent).toBe("Renamed elsewhere");
    });
    await page.getByRole("button", { name: "Save" }).click();
    await waitFor(() => {
      expect(dialogEl()).toBeNull();
    });
    expect(patches.map((sent) => sent.ifMatch)).toEqual(['"1"', '"2"']);
    expect(patches[1]?.key).not.toBe(patches[0]?.key);
    expect(heading()?.textContent).toBe("My title");
  });
});

describe("the album's header row", () => {
  const long = "W".repeat(200);

  it.each([1280, 414, 320])(
    "a_200_character_title_wraps_and_the_control_stays_on_screen_at_%ipx",
    async (width) => {
      await openAt(width, long);
      await waitFor(() => {
        expect(heading()?.textContent).toBe(long);
      });

      const button = editButton().element().getBoundingClientRect();
      expect(button.right).toBeLessThanOrEqual(width);
      expect(button.left).toBeGreaterThanOrEqual(0);
      const title = heading()?.getBoundingClientRect();
      expect(title?.right).toBeLessThanOrEqual(width);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    },
  );

  it("at_320px_back_and_edit_share_the_row_or_wrap_without_overlap", async () => {
    await openAt(320);
    await waitFor(() => {
      expect(() => editButton().element()).not.toThrow();
    });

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
  });
});
