import "../../../../../web/packages/tokens/dist/tokens.css";
import type { MountHandle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { mount } from "../src/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { loadTexts } from "../src/texts/index.ts";
import { axeViolations } from "./axe.ts";
import { silence } from "./silence.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const artist = { id: id("artist", 1), name: "Orchid Relay" };
const track = (n: number, title: string) => ({
  id: id("track", n),
  title,
  artists: [artist],
});
const album = { id: id("album", 1), title: "Copper Arc" };
const discs = [
  { number: 1, tracks: [track(1, "Moss")] },
  { number: 2, tracks: [track(2, "Fern")] },
];
const refused = (status: number, type: string, title: string) => () =>
  new Response(JSON.stringify({ type, title, status }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

let handle: MountHandle | undefined;
let el: HTMLElement;
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  await loadTexts("en");
});

async function open(
  route = "/",
  api: Record<string, unknown> = {},
  { locale = "de", clip = silence(20) } = {},
) {
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    session: { locale },
    api: {
      "GET /api/music/v1/albums": { items: [{ ...album, track_count: 1 }] },
      ["GET /api/music/v1/albums/" + album.id]: { ...album, discs },
      "GET /api/music/v1/artists": { items: [] },
      "GET /api/music/v1/tracks": { items: [] },
      "GET /api/music/v1/tracks?q=Zebra": { items: [] },
      ...api,
    },
  });
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = () => clip;
  el = document.body.appendChild(document.createElement("div"));
  el.style.height = "700px";
  handle = await mount(el, ctx);
  const ui = within(el);
  const press = async (name: string) =>
    userEvent.click(await ui.findByRole("button", { name }));
  return { ctx, ui, press };
}

test("plays an album in German", async () => {
  const { ui, press } = await open();
  expect(await ui.findByText("1 Titel")).toBeTruthy();
  expect(el.lang).toBe("de");
  for (const name of ["Alben", "Künstler", "Titel"])
    expect(ui.getByRole("button", { name })).toBeTruthy();
  await userEvent.click(ui.getByText(album.title));
  await press("Album abspielen");

  const player = within(await ui.findByRole("region", { name: "Player" }));
  await vi.waitFor(() => {
    expect(el.querySelector("audio")?.paused).toBe(false);
  });
  expect(player.getByRole("status").textContent).toContain("Moss");
  expect(player.getByLabelText("Wiedergabe")).toBeTruthy();
  await userEvent.click(player.getByRole("button", { name: "Nächster Titel" }));
  await vi.waitFor(() => {
    expect(player.getByRole("status").textContent).toContain("Fern");
  });
  expect(player.getByRole("button", { name: "Vorheriger Titel" })).toBeTruthy();
  expect(ui.getByText("CD 2")).toBeTruthy();
  expect(ui.getByRole("button", { name: "„Fern“ anhalten" })).toBeTruthy();
  expect(await axeViolations(el)).toEqual([]);
});

test("says in German why a track does not play", async () => {
  const { ctx, ui, press } = await open(
    "/album/" + album.id,
    Object.fromEntries(
      [1, 2].map((n) => [
        `HEAD /api/music/v1/tracks/${id("track", n)}/stream`,
        () => new Response(null, { status: n === 1 ? 503 : 500 }),
      ]),
    ),
    { clip: "data:audio/wav;base64,bm90IGF1ZGlv" },
  );
  await press("Album abspielen");
  expect((await ui.findByRole("alert")).textContent).toBe(
    "„Fern“ lässt sich nicht abspielen. Der Titel konnte nicht geladen werden.",
  );
  expect(
    ui.getByRole("button", { name: "Noch einmal versuchen" }),
  ).toBeTruthy();
  expect(ctx.calls.toast.map(({ message }) => message)).toEqual([
    "„Moss“ wurde übersprungen. Sein Speicherort ist gerade nicht erreichbar.",
  ]);
});

test("looks for a track in German", async () => {
  const { ui, press } = await open("/", {
    "GET /api/music/v1/library": { mounted: { total: 1204, waiting: 1084 } },
  });
  expect(
    await ui.findByText(
      "Bisher sind 120 von 1.204 Titeln aus eingebundenen Ordnern eingelesen.",
    ),
  ).toBeTruthy();
  await press("Künstler");
  expect(await ui.findByText("Noch keine Künstler")).toBeTruthy();
  await press("Titel");
  expect(await ui.findByText("Noch keine Titel")).toBeTruthy();
  expect(ui.getByText(de.empty.add)).toBeTruthy();
  await press("Titel suchen");
  await userEvent.type(await ui.findByLabelText("Name des Titels"), "Zebra");
  await press("Suchen");
  expect(await ui.findByText("Keine passenden Titel")).toBeTruthy();
});

test("shows what the server refuses in German", async () => {
  const { ui } = await open("/album/" + album.id, {
    ["GET /api/music/v1/albums/" + album.id]: refused(
      404,
      "urn:stube:problem:not-found",
      "Not found",
    ),
  });
  expect(await ui.findByText("Das wurde nicht gefunden")).toBeTruthy();
  expect(ui.getByText(de.chooseView)).toBeTruthy();
});

test("speaks to a person who chose Sie", async () => {
  const { ui } = await open("/nowhere", {}, { locale: "de-x-formal" });
  expect(await ui.findByText(deFormal.chooseView)).toBeTruthy();
  expect(sayingDu(de)).not.toBeNull();
  expect(sayingDu(deFormal)).toBeNull();
});

/** The fixed texts of a catalogue by their path. */
function said(texts: object, path = ""): [string, string][] {
  return Object.entries(texts).flatMap(([key, value]: [string, unknown]) => {
    const at = path + key;
    if (typeof value === "string") return [[at, value]];
    if (typeof value === "object" && value) return said(value, `${at}.`);
    return [];
  });
}

test("translates every text", () => {
  const english = new Map(said(en));
  const same = said(de).filter(([at, words]) => english.get(at) === words);
  expect(same.map(([, words]) => words)).toEqual(["Player"]);
});
