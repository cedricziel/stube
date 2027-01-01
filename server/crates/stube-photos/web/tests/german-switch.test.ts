/** The window as a host opens it, in the language of the session. */
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { albumPath } from "../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();
Object.assign(HTMLElement.prototype, {
  showPopover: () => undefined,
  hidePopover: () => undefined,
});

describe("Photos for a German account", () => {
  it("opens_the_timeline_in_german", async () => {
    const { element, ctx } = open("/", {
      session: { kind: "user", role: "member", locale: "de" },
    });

    expect(
      await screen.findByRole("heading", { level: 1, name: "Mediathek" }),
    ).toBeTruthy();
    expect(
      await screen.findByRole("option", { name: /^Foto vom 12\. Juli 2026/ }),
    ).toBeTruthy();
    expect(element.lang).toBe("de");
    expect(ctx.calls.window).toContainEqual(["setTitle", "Fotos"]);
  });

  it("names_the_picture_of_a_tile_in_german", async () => {
    open("/", { session: { kind: "user", role: "member", locale: "de" } });

    const tile = await screen.findByRole("option", { name: /^Foto vom/ });
    expect(within(tile).getByRole("img").getAttribute("alt")).toMatch(
      /^Foto vom/,
    );
  });

  it("says_in_german_what_an_albums_menu_is_downloading", async () => {
    const { ctx } = open("/albums", {
      session: { kind: "user", role: "member", locale: "de" },
      albums: () => json({ items: [album(1)], next_cursor: null }),
      other: (url) =>
        url.pathname === "/api/photos/v1/downloads"
          ? json({
              items: 3,
              bytes: 1_800_000,
              name: "Album.zip",
              download: "/download",
            })
          : undefined,
    });
    const toasts: string[] = [];
    ctx.toast = (message) => {
      toasts.push(message);
    };

    await fireEvent.contextMenu(await screen.findByText("Album 1"));
    await fireEvent.click(await screen.findByText("Album herunterladen"));

    await waitFor(() => {
      expect(toasts).toEqual([
        "Wird heruntergeladen: 3 Objekte, etwa 1,8\u00a0MB.",
      ]);
    });
  });

  it.each([
    [
      "is_down",
      () => new Response("no", { status: 502 }),
      "Das Album konnte nicht geändert werden",
    ],
    [
      "refuses",
      () => problem("Invalid", 422, "urn:stube:problem:validation"),
      "Etwas stimmt hier noch nicht",
    ],
  ])(
    "says_in_german_that_a_save_failed_when_the_server_%s",
    async (_, answer, words) => {
      open(albumPath(album(1).id), {
        session: { kind: "user", role: "member", locale: "de" },
        detail: () =>
          json(detailOf(1), {
            headers: { "content-type": "application/json", etag: '"1"' },
          }),
        assets: () => json({ items: [], next_cursor: null }),
        other: (_url, init) =>
          init?.method === "PATCH" ? answer() : undefined,
      });

      await fireEvent.click(
        await screen.findByRole("button", { name: "Album bearbeiten" }),
      );
      const dialog = within(
        await screen.findByRole("dialog", { name: "Album bearbeiten" }),
      );
      await fireEvent.input(
        dialog.getByRole("textbox", { name: /Name des Albums/ }),
        { target: { value: "Neu" } },
      );
      await fireEvent.click(dialog.getByRole("button", { name: "Speichern" }));

      expect(await dialog.findByText(new RegExp(words))).toBeTruthy();
    },
  );

  it("asks_a_formal_account_with_sie", async () => {
    open("/", {
      session: { kind: "user", role: "member", locale: "de-x-formal" },
      timeline: () => new Response("no", { status: 502 }),
    });

    expect((await screen.findByRole("alert")).textContent).toContain(
      "Die Mediathek konnte nicht geladen werden",
    );
  });

  it("offers_another_try_when_the_timeline_did_not_load", async () => {
    let down = true;
    open("/", {
      session: { kind: "user", role: "member", locale: "de" },
      timeline: () => (down ? new Response("no", { status: 502 }) : undefined),
    });

    const retry = await screen.findByRole("button", {
      name: "Noch einmal versuchen",
    });
    down = false;
    await fireEvent.click(retry);

    expect(
      await screen.findByRole("option", { name: /^Foto vom/ }),
    ).toBeTruthy();
  });

  it("stays_english_for_others", async () => {
    const { element, ctx } = open("/", {
      session: { kind: "user", role: "member", locale: "fr" },
    });

    expect(
      await screen.findByRole("heading", { level: 1, name: "Timeline" }),
    ).toBeTruthy();
    expect(element.lang).toBe("");
    expect(ctx.calls.window).toContainEqual(["setTitle", "Photos"]);
  });

  it("has_the_sharing_panel_in_german", async () => {
    open(albumPath(album(1).id), {
      session: { kind: "user", role: "member", locale: "de" },
      detail: () => json(detailOf(1)),
      assets: () => json({ items: [], next_cursor: null }),
      other: (url) =>
        url.pathname.startsWith("/api/v1/") ? pageOf([]) : undefined,
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Album teilen" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "„Album 1“ teilen" }),
    );
    expect(
      await dialog.findByText(
        "Wer Zugriff hat, sehen nur Personen, die das hier teilen können.",
      ),
    ).toBeTruthy();
  });

  it("says_in_german_why_the_server_refused", async () => {
    open(albumPath(album(1).id), {
      session: { kind: "user", role: "member", locale: "de" },
      detail: () => problem("Starting", 503, "urn:stube:problem:not-ready"),
    });

    expect(await screen.findByText("Stube startet noch")).toBeTruthy();
    expect(screen.queryByText("Starting")).toBeNull();
  });
});
