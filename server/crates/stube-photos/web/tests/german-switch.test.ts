/** The window as a host opens it, in the language of the session. */
import { fireEvent, screen, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, pageOf, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();
Object.assign(HTMLElement.prototype, { showPopover: () => undefined, hidePopover: () => undefined });

describe("Photos for a German account", () => {
  it("opens_the_timeline_in_german", async () => {
    const { element, ctx } = open("/", { session: { kind: "user", role: "member", locale: "de" } });

    expect(await screen.findByRole("heading", { level: 1, name: "Mediathek" })).toBeTruthy();
    expect(await screen.findByRole("option", { name: /^Foto vom 12\. Juli 2026/ })).toBeTruthy();
    expect(element.lang).toBe("de");
    expect(ctx.calls.window).toContainEqual(["setTitle", "Fotos"]);
  });

  it("names_the_picture_of_a_tile_in_german", async () => {
    open("/", { session: { kind: "user", role: "member", locale: "de" } });

    const tile = await screen.findByRole("option", { name: /^Foto vom/ });
    expect(within(tile).getByRole("img").getAttribute("alt")).toMatch(/^Foto vom/);
  });

  it("asks_a_formal_account_with_sie", async () => {
    open("/", { session: { kind: "user", role: "member", locale: "de-x-formal" }, timeline: () => new Response("no", { status: 502 }) });

    expect((await screen.findByRole("alert")).textContent).toContain("Die Mediathek konnte nicht geladen werden");
  });

  it("stays_english_for_others", async () => {
    const { element, ctx } = open("/", { session: { kind: "user", role: "member", locale: "fr" } });

    expect(await screen.findByRole("heading", { level: 1, name: "Timeline" })).toBeTruthy();
    expect(element.lang).toBe("");
    expect(ctx.calls.window).toContainEqual(["setTitle", "Photos"]);
  });

  it("has_the_sharing_panel_in_german", async () => {
    open(albumPath(album(1).id), {
      session: { kind: "user", role: "member", locale: "de" },
      detail: () => json(detailOf(1)),
      assets: () => json({ items: [], next_cursor: null }),
      other: (url) => (url.pathname.startsWith("/api/v1/") ? pageOf([]) : undefined),
    });

    await fireEvent.click(await screen.findByRole("button", { name: "Album teilen" }));
    const dialog = within(await screen.findByRole("dialog", { name: "„Album 1“ teilen" }));
    expect(await dialog.findByText("Wer Zugriff hat, sehen nur Personen, die das hier teilen können.")).toBeTruthy();
  });

  it("says_in_german_why_the_server_refused", async () => {
    open(albumPath(album(1).id), {
      session: { kind: "user", role: "member", locale: "de" },
      detail: () => problem("Starting", 503, "urn:stube:problem:not-ready"),
    });

    expect(await screen.findByText("Stube startet noch")).toBeTruthy();
    expect(screen.queryByText("Starting")).toBeNull();
  });

  it("says_in_german_what_failed_when_the_server_does_not_explain", async () => {
    open(albumPath(album(1).id), { session: { kind: "user", role: "member", locale: "de" }, detail: () => new Response("no", { status: 502 }) });

    expect(await screen.findByText("Das Album konnte nicht geladen werden")).toBeTruthy();
  });
});
