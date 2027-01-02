import type { ModuleContext, Playing } from "@stube/sdk";
import { loadUiTexts } from "@stube/ui";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import App from "../../src/App.svelte";
import type { DesktopState } from "../../src/desktop/persist.ts";
import { loadTexts } from "../../src/texts/index.ts";
import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { axeViolations } from "../../../packages/ui/test/axe.ts";
import { largeText } from "../../../packages/ui/test/large-text.ts";
import {
  filesFixture,
  manifestFixture,
  sessionFixture,
  shellFixture,
} from "../fixtures.ts";
// Loaded here, not while a test waits for it.
import "../../src/dock/MiniPlayer.svelte";

const files = filesFixture();
const app = (id: string, name: string) => ({
  ...files,
  id,
  surface: { ...files.surface, nav: { name, icon: "folder" } },
  bundle: { ...files.bundle, windows: { multi: false } },
});
const modules = [app("files", "Files"), app("music", "Music")];
const manifest = { ...manifestFixture, modules };

let view: ReturnType<typeof mount> | undefined;
let start = "";
beforeEach(() => {
  start = location.href;
  history.replaceState(null, "");
});
afterEach(async () => {
  if (view) await unmount(view);
  view = undefined;
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
  document.body.replaceChildren();
  history.replaceState(null, "", start);
  await page.viewport(1280, 800);
});

/** The desktop with Files and then Music opened, and what Music has its window show. */
async function show(
  width: number,
  position: DesktopState["dock"]["position"] = "bottom",
) {
  await page.viewport(width, 800);
  await loadTexts("en");
  const { shell } = shellFixture(
    () => Promise.resolve(Response.json({ items: [], unread_count: 0 })),
    { manifest, compact: width < 720 },
  );
  const desktop = await shell.loadDesktop();
  const contexts: Record<string, ModuleContext> = {};
  view = mount(App, {
    target: document.body,
    props: {
      booted: {
        manifest,
        session: {
          ...sessionFixture,
          csrf_token: "c",
          admin: null,
          idle_expires_at: "2027-01-01T00:00:00Z",
        },
      },
      shell,
      desktop: { ...desktop, dock: { ...desktop.dock, position } },
      uiTexts: await loadUiTexts("en"),
      apple: false,
      loaderOptions: {
        contract: "1.0.0",
        svelte: "5",
        manifestSvelte: "5",
        importModule: () =>
          Promise.resolve({
            mount: (target: HTMLElement, ctx: ModuleContext) => {
              contexts[ctx.module.id] = ctx;
              target.textContent = "App content";
              return { unmount: () => undefined };
            },
          }),
        sharedStyles: () => [],
      },
    },
  });
  flushSync();
  const open = async (id: string) => {
    const module = modules.find((m) => m.id === id);
    const window = module && shell.windows.open(module);
    await vi.waitFor(
      () => {
        expect(contexts[id]).toBeDefined();
      },
      { timeout: 8000 },
    );
    return window ?? "";
  };
  await open("files");
  const music = await open("music");
  const play = (song: Partial<Playing> = {}) => {
    const steered = { toggle: vi.fn(), next: vi.fn(), show: vi.fn() };
    contexts["music"]?.window.setPlaying?.({
      title: "Moss",
      by: "Orchid Relay",
      cover: null,
      paused: false,
      ...steered,
      ...song,
    });
    return steered;
  };
  return { shell, music, open, play };
}

const player = () => document.querySelector<HTMLElement>("[data-playing]");
const there = () => expect.poll(player).not.toBeNull();
const gone = () => expect.poll(player).toBeNull();
const button = (name: string) =>
  [...(player()?.querySelectorAll("button") ?? [])].find(
    (b) => b.getAttribute("aria-label") === name,
  );
const press = async (name: string) => {
  const found = button(name);
  if (!found) throw new Error(`no button ${name}`);
  await userEvent.click(found);
};
const SHOW = "Moss, Orchid Relay: show in Music";
const seen = (selector: string) => {
  const found = player()?.querySelector(selector);
  return found?.checkVisibility() ? found.textContent : undefined;
};
const box = (el: Element | null | undefined) => {
  if (!el) throw new Error("nothing to measure");
  return el.getBoundingClientRect();
};

describe("the small player", () => {
  it("stays_in_the_dock_while_there_is_a_song", async () => {
    const { shell, music, open, play } = await show(1280);
    expect(player()).toBeNull();
    const sound = play();
    await there();
    expect(shell.windows.focusedEntry()?.id).toBe(music);
    const search = document.querySelector(".dock .search");
    const before = box(search).x;

    await open("files");
    expect(player()).not.toBeNull();
    expect(box(search).x).toBe(before);
    await press("Pause");
    await press("Next track");
    expect(sound.toggle).toHaveBeenCalledOnce();
    expect(sound.next).toHaveBeenCalledOnce();

    await press(SHOW);
    expect(shell.windows.focusedEntry()?.id).toBe(music);
    expect(sound.show).toHaveBeenCalledOnce();
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("follows_the_song", async () => {
    const { play } = await show(1280);
    play();
    await there();
    play({ title: "Sage", paused: true, next: undefined as never });
    await expect.poll(() => seen(".title")).toBe("Sage");
    expect(button("Play")).toBeDefined();
    expect(button("Next track")?.disabled).toBe(true);
  });

  it("stands_above_a_phones_bar_while_music_is_not_in_front", async () => {
    const { shell, open, play } = await show(390);
    play();
    flushSync();
    expect(player()).toBeNull();

    shell.windows.showHome();
    await there();
    expect(seen(".by")).toBe("Orchid Relay");
    const bar = box(document.querySelector(".bottom-bar"));
    expect(box(player()).bottom).toBe(bar.top);
    expect(box(document.querySelector(".area")).bottom).toBe(box(player()).top);

    await open("files");
    await there();
    expect(await axeViolations(player() ?? document.body)).toEqual([]);
    await press(SHOW);
    await gone();
  });

  it.each([320, 390])(
    "shows_only_the_title_with_large_text_on_a_phone_of_%i",
    async (width) => {
      largeText(2);
      const { shell, play } = await show(width);
      shell.windows.showHome();
      play({ title: "The long way home through the valley of the moss" });
      await there();
      expect(seen(".title")).toContain("The long way");
      expect(seen(".by")).toBeUndefined();
      expect(
        button(
          "The long way home through the valley of the moss, Orchid Relay: show in Music",
        ),
      ).toBeDefined();
      expect(box(player()).width).toBe(width);
      for (const each of player()?.querySelectorAll("button") ?? [])
        expect(box(each).right).toBeLessThanOrEqual(width - 4);
      expect(document.documentElement.scrollWidth).toBe(width);
    },
  );

  it("shows_the_cover_and_pause_in_a_dock_at_the_side", async () => {
    const { play } = await show(1280, "left");
    play();
    await there();
    expect(
      [...(player()?.querySelectorAll("button") ?? [])].map((b) =>
        b.getAttribute("aria-label"),
      ),
    ).toEqual([SHOW, "Pause"]);
    const card = box(document.querySelector(".dock .card"));
    expect(box(player()).left).toBeGreaterThanOrEqual(card.left);
    expect(box(player()).right).toBeLessThanOrEqual(card.right);
  });

  it("keeps_its_buttons_in_a_narrow_dock", async () => {
    const { play } = await show(730);
    play({ title: "The long way home through the valley of the moss" });
    await there();
    const card = box(document.querySelector(".dock .card"));
    for (const each of player()?.querySelectorAll("button") ?? []) {
      expect(box(each).width).toBeGreaterThanOrEqual(40);
      expect(box(each).right).toBeLessThanOrEqual(box(player()).right);
    }
    expect(
      box(document.querySelector(".dock [aria-haspopup=menu]:last-of-type"))
        .right,
    ).toBeLessThanOrEqual(card.right);
  });

  it("is_one_of_the_docks_stops_for_the_arrow_keys", async () => {
    const { play } = await show(1280);
    play();
    await there();
    document.querySelector<HTMLElement>(".dock .search")?.focus();
    const steps = [];
    for (let n = 0; n < 3; n++) {
      await userEvent.keyboard("{ArrowRight}");
      steps.push(document.activeElement?.getAttribute("aria-label"));
    }
    expect(steps).toEqual([SHOW, "Pause", "Next track"]);
  });

  it("comes_before_a_phones_bar_with_tab", async () => {
    const { shell, play } = await show(390);
    play();
    shell.windows.showHome();
    await there();
    button(SHOW)?.focus();
    await userEvent.tab();
    expect(document.activeElement).toBe(button("Pause"));
    await userEvent.tab();
    expect(document.activeElement?.closest(".bottom-bar")).not.toBeNull();
  });

  it.each([390, 1280])(
    "hands_its_focus_to_the_bar_when_it_goes_at_%i",
    async (width) => {
      const { shell, music, open, play } = await show(width);
      await open("files");
      play();
      await there();
      const bar = [
        ...document.querySelectorAll<HTMLElement>("nav[data-dock] button"),
      ].filter((b) => b.checkVisibility() && !player()?.contains(b));
      const next = bar.find(
        (b) =>
          (player()?.compareDocumentPosition(b) ?? 0) &
          Node.DOCUMENT_POSITION_FOLLOWING,
      );
      button("Pause")?.focus();
      expect(document.activeElement).toBe(button("Pause"));
      await shell.windows.close(music);
      await gone();
      await expect.poll(() => document.activeElement).toBe(next);
    },
  );
});
