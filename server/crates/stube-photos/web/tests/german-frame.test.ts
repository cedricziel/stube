import { render, screen, within } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { createRawSnippet } from "svelte";
import { describe, expect, it } from "vitest";
import { emptyState } from "../src/empty-state.ts";
import Lazy from "../src/Lazy.svelte";
import MorePhotos from "../src/MorePhotos.svelte";
import PhotosNav from "../src/PhotosNav.svelte";
import PhotosSidebar from "../src/PhotosSidebar.svelte";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { PHOTOS_TEXTS, type PhotosTexts } from "../src/texts/index.ts";
import { album, json, pageOf } from "./albums-helpers.ts";

const speaking = (texts: PhotosTexts) => new Map([[PHOTOS_TEXTS, texts]]);

/** Lists with one own album and one shared album with three new photos. */
function api() {
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (target) => {
    const url = new URL(target, "http://stube.test");
    if (url.pathname !== "/api/photos/v1/albums")
      return Promise.resolve(json(null));
    return Promise.resolve(
      url.searchParams.get("filter") === "shared"
        ? pageOf([album(2, { role: "viewer", shared: true, new_count: 3 })])
        : pageOf([album(1)]),
    );
  };
  return ctx.api;
}

const nothing = () => undefined;
const signal = new AbortController().signal;

describe("The Photos frame in German", () => {
  it("names_the_places_in_the_sidebar_as_the_phone_does", async () => {
    render(PhotosSidebar, {
      props: {
        api: api(),
        signal,
        current: "timeline",
        albums: true,
        people: true,
        changes: 0,
        onview: nothing,
        onpeople: nothing,
        onmap: nothing,
        onallalbums: nothing,
        onalbum: nothing,
        onnew: nothing,
        onmenu: () => false,
      },
      context: speaking(de),
    });

    const sidebar = within(
      screen.getByRole("navigation", { name: "Bereiche in Fotos" }),
    );
    for (const name of [
      "Mediathek",
      "Favoriten",
      "Archiv",
      "Personen",
      "Karte",
      "Alle Alben",
      "Neues Album",
    ])
      expect(sidebar.getByRole("button", { name })).toBeTruthy();
    expect(sidebar.getByRole("heading", { name: "Alben" })).toBeTruthy();
    expect(
      await sidebar.findByRole("heading", { name: "Mit mir geteilt" }),
    ).toBeTruthy();
    expect(
      sidebar.getByRole("button", { name: /Album 2/ }).textContent,
    ).toContain("3 neu");
  });

  it("names_the_tabs_and_counts_what_is_new", async () => {
    render(PhotosNav, {
      props: {
        api: api(),
        signal,
        changes: 0,
        people: true,
        map: true,
        current: "timeline",
        onselect: nothing,
      },
      context: speaking(de),
    });

    const tabs = within(
      screen.getByRole("navigation", { name: "Bereiche in Fotos" }),
    );
    expect(tabs.getByRole("button", { name: "Mediathek" })).toBeTruthy();
    expect(tabs.getByRole("button", { name: "Personen" })).toBeTruthy();
    expect(tabs.getByRole("button", { name: "Karte" })).toBeTruthy();
    expect(
      await tabs.findByRole("button", { name: /^Alben\s*1\s*neu$/ }),
    ).toBeTruthy();
  });

  it("says_what_an_empty_view_lacks", () => {
    expect(emptyState("timeline", "all", de)).toMatchObject({
      title: "Noch keine Fotos",
      description: "Hier erscheinen die Fotos aus der Mediathek des Haushalts.",
    });
    expect(emptyState("timeline", "video", de).title).toBe("Noch keine Videos");
    expect(emptyState("favourites", "all", de).title).toBe(
      "Noch keine Favoriten",
    );
    expect(emptyState("favourites", "video", de)).toMatchObject({
      title: "Keine Videos unter den Favoriten",
      description: "Markiere ein Video als Favorit, dann erscheint es hier.",
    });
    expect(emptyState("favourites", "all", deFormal).description).toBe(
      "Markieren Sie ein Foto als Favorit, dann erscheint es hier.",
    );
    expect(emptyState("archive", "all", de)).toMatchObject({
      title: "Nichts archiviert",
      description: "Hier erscheinen archivierte Fotos.",
    });
    expect(emptyState("archive", "photo", deFormal).title).toBe(
      "Keine Fotos im Archiv",
    );
  });

  it("says_that_a_part_did_not_load_with_du_or_sie", async () => {
    const children = createRawSnippet(() => ({ render: () => "<p></p>" }));
    const load = () => Promise.reject<string>(new TypeError("gone"));
    const view = render(Lazy, {
      props: { load, children, onback: nothing },
      context: speaking(de),
    });

    expect((await screen.findByRole("alert")).textContent).toContain(
      "Lade die Seite neu und versuche es noch einmal.",
    );
    expect(screen.getByRole("button", { name: "Neu laden" })).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Zurück zu den Alben" }),
    ).toBeTruthy();
    view.unmount();

    render(Lazy, {
      props: { load, children, reload: false },
      context: speaking(deFormal),
    });
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Ihre Dateien sind noch nicht hochgeladen.",
    );
  });

  it("offers_the_next_page_again", () => {
    render(MorePhotos, {
      props: {
        now: "error",
        problem: "x",
        after: null,
        onmore: () => Promise.resolve(),
      },
      context: speaking(de),
    });

    expect(
      screen.getByRole("button", { name: "Noch einmal versuchen" }),
    ).toBeTruthy();
  });
});
