import "../../../../../web/packages/tokens/dist/tokens.css";
import type { Playing } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import { silence } from "./silence.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const track = (n: number, title: string) => ({
  id: id("track", n),
  title,
  artists: [{ id: id("artist", 1), name: "Orchid Relay" }],
});
const tracks = [track(1, "Moss"), track(2, "Fern"), track(3, "Sage")];
const album = { id: id("album", 1), title: "Copper Arc" };
const stream = (n: number) =>
  `HEAD /api/music/v1/tracks/${id("track", n)}/stream`;

const closers: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const close of closers.splice(0)) await close();
  vi.restoreAllMocks();
});

interface Options {
  seconds?: number;
  broken?: readonly number[];
  status?: () => number | Promise<number>;
  route?: string;
  artwork?: string;
  /** The songs of the list belong to no album. */
  single?: boolean;
}

function open({
  seconds = 20,
  broken = [],
  status = () => 200,
  route = "/album/" + album.id,
  artwork,
  single = false,
}: Options = {}) {
  const head = async () => new Response(null, { status: await status() });
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    api: {
      ["GET /api/music/v1/albums/" + album.id]: {
        ...album,
        artwork,
        discs: [{ number: 1, tracks }],
      },
      "GET /api/music/v1/artists": { items: [] },
      "GET /api/music/v1/tracks": {
        items: tracks.map((item) => ({
          ...item,
          album: single
            ? null
            : { id: id("album", 2), title: "Salt Road", artwork: null },
        })),
      },
      [stream(1)]: head,
      [stream(2)]: head,
      [stream(3)]: head,
    },
  });
  const clip = silence(seconds);
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = (path) => {
    const n = Number(/5b1(\d)\/stream$/.exec(path)?.[1]);
    if (!n) return new URL(path, location.href).href;
    return broken.includes(n)
      ? `data:audio/wav;base64,bm90IGF1ZGlv#${String(n)}`
      : `${clip}#${String(n)}`;
  };
  const el = document.createElement("div");
  el.style.height = "700px";
  document.body.append(el);
  const handle = mount(el, ctx);
  const ui = within(el);
  const audio = () => {
    const found = el.querySelector("audio");
    if (!found) throw new Error("no audio element");
    return found;
  };
  const player = () => within(ui.getByRole("region", { name: "Player" }));
  const close = async () => {
    await (await handle).unmount();
    el.remove();
  };
  closers.push(close);
  return {
    ctx,
    el,
    ui,
    audio,
    player,
    close,
    press: async (name: string) =>
      userEvent.click(await ui.findByRole("button", { name })),
    playing: (n: number) =>
      vi.waitFor(() => {
        expect(audio().src.endsWith("#" + String(n))).toBe(true);
        expect(audio().paused).toBe(false);
      }, 5000),
  };
}

test("music_album_plays_in_order", async () => {
  const { el, ui, audio, press, playing } = open({ seconds: 0.4 });
  const started: string[] = [];
  await ui.findByRole("button", { name: "Play album" });
  expect(ui.queryByRole("region", { name: "Player" })).toBeNull();
  audio().addEventListener("playing", () => {
    started.push(audio().src.slice(-2));
  });
  await press("Play album");
  await playing(3);
  await vi.waitFor(() => {
    expect(audio().ended).toBe(true);
  });
  expect(started).toEqual(["#1", "#2", "#3"]);
  // Its own controls, not the browser's.
  expect(audio().controls).toBe(false);
  expect(await axeViolations(el)).toEqual([]);
  expect(el.scrollWidth).toBeLessThanOrEqual(el.clientWidth);
});

test("music_next_and_previous_work_from_the_keyboard", async () => {
  const { ui, player, audio, press, playing } = open();
  await press("Play Fern");
  await playing(2);
  expect(player().getByRole("status").textContent).toContain("Fern");
  expect(player().getByRole("status").textContent).toContain("Orchid Relay");
  player().getByRole("button", { name: "Next track" }).focus();
  await userEvent.keyboard("{Enter}");
  await playing(3);
  expect(
    ui.getByRole("button", { name: "Next track" }).hasAttribute("disabled"),
  ).toBe(true);
  await press("Previous track");
  await playing(2);
  audio().currentTime = 8;
  await press("Previous track");
  await vi.waitFor(() => {
    expect(audio().currentTime).toBeLessThan(3);
  });
  await playing(2);
});

test("music_keeps_playing_while_browsing_and_stops_on_close", async () => {
  const { ctx, audio, press, playing, close } = open({ route: "/tracks" });
  await press("Play Moss");
  await playing(1);
  const element = audio();
  ctx.navigate("/artists");
  await vi.waitFor(() => {
    expect(ctx.calls.api).toContain("GET /api/music/v1/artists");
  });
  expect(audio()).toBe(element);
  expect(element.paused).toBe(false);
  await close();
  expect(element.paused).toBe(true);
  expect(element.hasAttribute("src")).toBe(false);
});

test("music_skips_a_format_the_browser_cannot_play", async () => {
  const { ctx, press, playing, player } = open({ broken: [1, 3] });
  await press("Play album");
  await playing(2);
  expect(ctx.calls.toast.map((t) => t.message)).toEqual([
    "Skipped Moss. This browser can’t play its format.",
  ]);
  await press("Next track");
  await vi.waitFor(() => {
    expect(player().getByRole("alert").textContent).toContain(
      "Can’t play Sage. This browser can’t play its format.",
    );
  });
  expect(player().queryByRole("button", { name: "Try again" })).toBeNull();
});

test("music_retries_a_failure_it_cannot_explain", async () => {
  const { press, player } = open({ broken: [3], status: () => 500 });
  await press("Play Sage");
  await vi.waitFor(() => {
    expect(player().getByRole("alert").textContent).toContain(
      "Can’t play Sage. It couldn’t be loaded.",
    );
  });
  await press("Try again");
  await vi.waitFor(() => {
    expect(player().getByRole("alert")).toBeTruthy();
  });
});

test("music_a_late_answer_about_a_failure_leaves_the_track_chosen_since", async () => {
  let answer: (status: number) => void = () => undefined;
  const { ctx, press, playing, player } = open({
    broken: [1],
    status: () => new Promise((resolve) => (answer = resolve)),
  });
  await press("Play Moss");
  await vi.waitFor(() => {
    expect(ctx.calls.api).toContain(stream(1));
  });
  await press("Play Sage");
  await playing(3);
  answer(404);
  await new Promise((resolve) => setTimeout(resolve, 100));
  await playing(3);
  expect(player().getByRole("status").textContent).toContain("Sage");
  expect(player().queryByRole("alert")).toBeNull();
  expect(ctx.calls.toast).toEqual([]);
});

test("music_stops_when_access_is_gone", async () => {
  let status = 200;
  const { ui, player, audio, press, playing } = open({
    status: () => status,
  });
  await press("Play album");
  await playing(1);
  status = 404;
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => {
    expect(player().getByRole("alert").textContent).toContain(
      "This track is no longer available to you.",
    );
  });
  expect(audio().hasAttribute("src")).toBe(false);
  expect(audio().paused).toBe(true);
  expect(ui.queryByRole("button", { name: "Next track" })).toBeNull();
});

test("music_second_player_pauses_the_first", async () => {
  const first = open();
  await first.press("Play album");
  await first.playing(1);
  const second = open();
  await second.press("Play album");
  await second.playing(1);
  await vi.waitFor(() => {
    expect(first.audio().paused).toBe(true);
  });
});

test("music_play_and_pause_are_one_button_that_says_which", async () => {
  const { player, audio, press, playing } = open();
  await press("Play Moss");
  await playing(1);
  await userEvent.click(player().getByRole("button", { name: "Pause" }));
  await vi.waitFor(() => {
    expect(audio().paused).toBe(true);
    expect(player().getByRole("button", { name: "Play" })).toBeTruthy();
  });
  await userEvent.click(player().getByRole("button", { name: "Play" }));
  await playing(1);
});

test("music_position_is_set_by_keyboard_and_shown_as_time", async () => {
  const { el, player, audio, press, playing } = open({ seconds: 90 });
  await press("Play Moss");
  await playing(1);
  await userEvent.click(player().getByRole("button", { name: "Pause" }));
  const position = await vi.waitFor(() => {
    const found = player().getByRole<HTMLInputElement>("slider", {
      name: "Position",
    });
    expect(found.disabled).toBe(false);
    return found;
  });
  audio().currentTime = 0;
  position.focus();
  await userEvent.keyboard("{ArrowRight}{ArrowRight}{ArrowRight}{ArrowLeft}");
  await vi.waitFor(() => {
    expect(audio().currentTime).toBeCloseTo(10, 0);
    expect(position.getAttribute("aria-valuetext")).toBe("0:10 of 1:30");
  });
  expect(el.textContent).toContain("0:10");
  expect(el.textContent).toContain("1:30");
  await userEvent.keyboard(" ");
  await playing(1);
  expect(await axeViolations(el)).toEqual([]);
});

test("music_volume_is_offered_where_there_is_room_for_it", async () => {
  const { el, player, audio, press, playing } = open();
  await press("Play Moss");
  await playing(1);
  // A phone has buttons of its own for this.
  expect(player().queryByRole("slider", { name: "Volume" })).toBeNull();
  el.style.width = "900px";
  const volume = await vi.waitFor(() =>
    player().getByRole("slider", { name: "Volume" }),
  );
  volume.focus();
  await userEvent.keyboard("{ArrowLeft}");
  await vi.waitFor(() => {
    expect(audio().volume).toBeCloseTo(0.95);
    expect(volume.getAttribute("aria-valuetext")).toBe("95%");
  });
});

test("music_names_a_disc_only_when_there_is_more_than_one", async () => {
  const { ui } = open();
  await ui.findByRole("button", { name: "Play Moss" });
  expect(ui.queryByRole("heading", { name: "Disc 1" })).toBeNull();
});

const box = (element: Element) => element.getBoundingClientRect();

test("music_wide_player_is_one_band", async () => {
  const { el, player, press, playing } = open();
  el.style.width = "900px";
  await press("Play Moss");
  await playing(1);
  const title = box(player().getByRole("status"));
  const pause = box(player().getByRole("button", { name: "Pause" }));
  const position = box(player().getByRole("slider", { name: "Position" }));
  const volume = box(player().getByRole("slider", { name: "Volume" }));
  expect(title.right).toBeLessThanOrEqual(position.left);
  expect(volume.left).toBeGreaterThanOrEqual(position.right);
  // The position sits under the buttons, and the title beside both.
  expect(position.top).toBeGreaterThanOrEqual(pause.bottom);
  expect(title.top).toBeGreaterThanOrEqual(pause.top);
  expect(title.bottom).toBeLessThanOrEqual(position.bottom);
});

test("music_speaker_button_mutes_and_unmutes", async () => {
  const { el, player, audio, press, playing } = open();
  el.style.width = "900px";
  await press("Play Moss");
  await playing(1);
  const volume = player().getByRole("slider", { name: "Volume" });
  await userEvent.click(player().getByRole("button", { name: "Mute" }));
  await vi.waitFor(() => {
    expect(audio().muted).toBe(true);
    expect(volume.getAttribute("aria-valuetext")).toBe("Muted");
  });
  await userEvent.click(player().getByRole("button", { name: "Unmute" }));
  await vi.waitFor(() => {
    expect(audio().muted).toBe(false);
    expect(volume.getAttribute("aria-valuetext")).toBe("100%");
  });
  // Moving the slider is asking to hear something.
  await userEvent.click(player().getByRole("button", { name: "Mute" }));
  volume.focus();
  await userEvent.keyboard("{ArrowLeft}");
  await vi.waitFor(() => {
    expect(audio().muted).toBe(false);
  });
});

test("music_marks_the_row_that_plays_and_its_button_pauses_it", async () => {
  const { ui, audio, press, playing } = open();
  await press("Play Fern");
  await playing(2);
  const current = () =>
    ui
      .getAllByRole("button")
      .filter((button) => button.getAttribute("aria-current") === "true")
      .map((button) => button.textContent.replace(/\s+/g, " ").trim());
  expect(current()).toEqual(["Fern Orchid Relay"]);
  audio().currentTime = 5;
  await press("Pause Fern");
  await vi.waitFor(() => {
    expect(audio().paused).toBe(true);
  });
  expect(current()).toEqual(["Fern Orchid Relay"]);
  await press("Play Fern");
  await playing(2);
  expect(audio().currentTime).toBeGreaterThanOrEqual(5);
});

test("music_says_that_a_track_is_still_loading", async () => {
  const { player, audio, press, playing } = open();
  await press("Play Moss");
  await playing(1);
  audio().dispatchEvent(new Event("waiting"));
  await vi.waitFor(() => {
    expect(player().getByRole("status").textContent).toContain("Loading");
  });
  audio().dispatchEvent(new Event("playing"));
  await vi.waitFor(() => {
    expect(player().getByRole("status").textContent).not.toContain("Loading");
  });
});

test("music_space_does_only_what_the_focused_control_does", async () => {
  const { ui, player, audio, press, playing } = open({ route: "/tracks" });
  await press("Play Moss");
  await playing(1);
  await userEvent.click(player().getByRole("button", { name: "Pause" }));
  await press("Search tracks");
  const search = await ui.findByLabelText<HTMLInputElement>("Track title");
  search.focus();
  await userEvent.keyboard("a b");
  expect(search.value).toBe("a b");
  expect(audio().paused).toBe(true);
  player().getByRole("button", { name: "Next track" }).focus();
  await userEvent.keyboard(" ");
  await playing(2);
});

test.each(["row", "player"])(
  "music_loads_a_failed_track_again_from_the_%s_button",
  async (place) => {
    const broken = [1];
    const { ui, player, audio, press, playing } = open({
      broken,
      status: () => 500,
      route: "/tracks",
    });
    await press("Play Moss");
    await ui.findByRole("alert");
    // It is stopped, and both places say so.
    const again = () =>
      place === "row"
        ? ui.getByRole("button", { name: "Play Moss" })
        : player().getByRole("button", { name: "Play" });
    await vi.waitFor(() => {
      expect(player().getByRole("button", { name: "Play" })).toBeDefined();
      expect(ui.getByRole("button", { name: "Play Moss" })).toBeDefined();
    });
    expect(audio().error).not.toBeNull();
    broken.length = 0;
    await userEvent.click(again());
    await playing(1);
    expect(audio().error).toBeNull();
  },
);

test.each(["row", "player"])(
  "music_shows_a_track_that_broke_as_stopped_and_loads_it_from_the_%s_button",
  async (place) => {
    const { ui, player, audio, press, playing } = open({
      status: () => 500,
      route: "/tracks",
    });
    await press("Play Moss");
    await playing(1);
    await vi.waitFor(() => {
      expect(audio().currentTime).toBeGreaterThan(0);
    });
    // It breaks while it plays: the element holds an error and says it plays.
    Object.defineProperty(audio(), "error", {
      configurable: true,
      value: { code: MediaError.MEDIA_ERR_NETWORK },
    });
    audio().dispatchEvent(new Event("error"));
    await ui.findByRole("alert");
    await vi.waitFor(() => {
      expect(player().getByRole("button", { name: "Play" })).toBeDefined();
      expect(ui.getByRole("button", { name: "Play Moss" })).toBeDefined();
    });
    let loads = 0;
    audio().addEventListener("loadstart", () => {
      loads += 1;
      Reflect.deleteProperty(audio(), "error");
    });
    await userEvent.click(
      place === "row"
        ? ui.getByRole("button", { name: "Play Moss" })
        : player().getByRole("button", { name: "Play" }),
    );
    await vi.waitFor(() => {
      expect(loads).toBe(1);
    });
    await playing(1);
    await vi.waitFor(() => {
      expect(player().queryByRole("alert")).toBeNull();
    });
  },
);

/** What the browser would do with its media keys and on the lock screen. */
function mediaKeys() {
  const actions = new Map<string, MediaSessionActionHandler>();
  vi.spyOn(navigator.mediaSession, "setActionHandler").mockImplementation(
    (action, handler) => {
      if (handler) actions.set(action, handler);
      else actions.delete(action);
    },
  );
  const position = vi.spyOn(navigator.mediaSession, "setPositionState");
  return {
    actions,
    position,
    press: (
      action: MediaSessionAction,
      details: Partial<MediaSessionActionDetails> = {},
    ) => {
      const handler = actions.get(action);
      if (!handler) throw new Error("nobody listens to " + action);
      handler({ action, ...details });
    },
  };
}

const shown = () => {
  const now = navigator.mediaSession.metadata;
  return now && [now.title, now.artist, now.album];
};

test("music_tells_the_browser_what_plays", async () => {
  const { press, playing, close } = open({
    artwork: id("artwork", 1),
  });
  expect(shown()).toBeNull();
  await press("Play album");
  await playing(1);
  await vi.waitFor(() => {
    expect(shown()).toEqual(["Moss", "Orchid Relay", "Copper Arc"]);
    expect(navigator.mediaSession.playbackState).toBe("playing");
  });
  expect(
    navigator.mediaSession.metadata?.artwork.map(({ src }) => src),
  ).toEqual([expect.stringContaining("/artwork/" + id("artwork", 1))]);

  await press("Next track");
  await playing(2);
  await vi.waitFor(() => {
    expect(shown()?.[0]).toBe("Fern");
  });

  await close();
  closers.length = 0;
  expect(shown()).toBeNull();
  expect(navigator.mediaSession.playbackState).toBe("none");
});

test("music_tells_the_browser_the_album_of_a_track_in_a_list", async () => {
  const { press, playing } = open({ route: "/tracks" });
  await press("Play Sage");
  await playing(3);
  await vi.waitFor(() => {
    expect(shown()).toEqual(["Sage", "Orchid Relay", "Salt Road"]);
  });
});

test("music_media_keys_steer_the_player", async () => {
  const keys = mediaKeys();
  const { audio, press, playing, close } = open();
  await press("Play Fern");
  await playing(2);

  keys.press("pause");
  await vi.waitFor(() => {
    expect(audio().paused).toBe(true);
    expect(navigator.mediaSession.playbackState).toBe("paused");
  });
  keys.press("play");
  await playing(2);
  keys.press("seekto", { seekTime: 7 });
  await vi.waitFor(() => {
    expect(audio().currentTime).toBeGreaterThanOrEqual(7);
    const last = keys.position.mock.lastCall?.[0];
    expect(last?.duration).toBeCloseTo(20, 0);
    expect(last?.position).toBeGreaterThanOrEqual(7);
  });
  keys.press("previoustrack");
  await vi.waitFor(() => {
    expect(audio().currentTime).toBeLessThan(3);
  });
  await playing(2);
  keys.press("previoustrack");
  await playing(1);
  keys.press("nexttrack");
  await playing(2);
  keys.press("nexttrack");
  await playing(3);
  // Nothing comes after the last one, so the browser offers no such button.
  await vi.waitFor(() => {
    expect([...keys.actions.keys()].sort()).toEqual([
      "pause",
      "play",
      "previoustrack",
      "seekto",
    ]);
  });

  await close();
  closers.length = 0;
  expect([...keys.actions.keys()]).toEqual([]);
  expect(keys.position.mock.lastCall).toEqual([]);
});

test("music_tells_the_browser_nothing_about_a_track_that_is_gone", async () => {
  let code = 200;
  const { ui, press, playing } = open({ status: () => code });
  await press("Play Moss");
  await playing(1);
  await vi.waitFor(() => {
    expect(shown()?.[0]).toBe("Moss");
  });
  code = 404;
  window.dispatchEvent(new Event("focus"));
  await ui.findByText("This track is no longer available to you.");
  expect(shown()).toBeNull();
  expect(navigator.mediaSession.playbackState).toBe("none");
});

/** What the window last told its host about the song. */
const lastPlaying = ({ calls }: ReturnType<typeof open>["ctx"]) =>
  calls.window.filter(([name]) => name === "setPlaying").at(-1)?.[1] as
    Playing | null | undefined;

test("the_host_is_told_what_plays_and_can_steer_it", async () => {
  const { ctx, press, playing, audio } = open({ artwork: "0193" });
  const told = () => lastPlaying(ctx);
  await vi.waitFor(() => {
    expect(told()).toBeNull();
  });
  await press("Play album");
  await playing(1);
  await vi.waitFor(() => {
    expect(told()).toMatchObject({
      title: "Moss",
      by: "Orchid Relay",
      cover: new URL("/api/music/v1/artwork/0193?size=128", location.href).href,
      paused: false,
    });
  });
  told()?.toggle();
  await vi.waitFor(() => {
    expect(told()?.paused).toBe(true);
  });
  expect(audio().paused).toBe(true);
  told()?.next?.();
  await playing(2);
  expect(told()?.title).toBe("Fern");
  told()?.next?.();
  await playing(3);
  expect(told()).not.toHaveProperty("next");
});

test("the_song_is_in_view_on_its_album_when_the_host_asks_for_it", async () => {
  const { ctx, el, ui, press, playing } = open();
  el.style.height = "340px";
  await press("Play Sage");
  await playing(3);
  const show = () => lastPlaying(ctx)?.show();
  const inView = () =>
    vi.waitFor(() => {
      const row = ui.getByText("Sage", { selector: ".track *" });
      const song = row.closest(".track")?.getBoundingClientRect();
      const view = el.querySelector(".view")?.getBoundingClientRect();
      if (!song || !view) throw new Error("no list");
      expect(row.closest(".held")).not.toBeNull();
      expect(song.top).toBeGreaterThanOrEqual(view.top);
      expect(song.bottom).toBeLessThanOrEqual(view.bottom + 0.5);
    });

  ctx.navigate("/artists");
  await vi.waitFor(() => {
    expect(el.querySelector(".track")).toBeNull();
  });
  show();
  expect(ctx.route.path).toBe("/album/" + album.id);
  await inView();

  // The album is open already, at its top.
  el.querySelector(".view")?.scrollTo(0, 0);
  const opened = ctx.calls.navigate.length;
  show();
  await inView();
  expect(ctx.calls.navigate).toHaveLength(opened);
});

test("a_song_without_an_album_opens_by_itself_when_the_host_asks_for_it", async () => {
  const { ctx, press, playing } = open({ route: "/tracks", single: true });
  await press("Play Sage");
  await playing(3);
  ctx.navigate("/artists");
  lastPlaying(ctx)?.show();
  expect(ctx.route.path).toBe("/track/" + id("track", 3));
});

test("the_big_button_keeps_its_light_icon_under_the_pointer", async () => {
  const { player, press, playing } = open();
  await press("Play album");
  await playing(1);
  const button = player().getByRole("button", { name: "Pause" });
  const style = getComputedStyle(button);
  await userEvent.unhover(button);
  await vi.waitFor(() => {
    expect(button.getAnimations()).toHaveLength(0);
  });
  const { color, backgroundColor } = style;
  await userEvent.hover(button);
  await vi.waitFor(() => {
    expect(style.backgroundColor).not.toBe(backgroundColor);
    expect(button.getAnimations()).toHaveLength(0);
  });
  expect(style.color).toBe(color);
});
