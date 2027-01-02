<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Cover, IconButton } from "@stube/ui";
  import { artworkUrl } from "./artwork.ts";
  import { mediaKeys } from "./media-keys.ts";
  import { clock, type Now, type Playable } from "./player.ts";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    onnow,
    onshow,
  }: {
    ctx: ModuleContext;
    onnow: (now?: Now) => void;
    /** Shows the song, which they asked for outside this window. */
    onshow: (song: Playable) => void;
  } = $props();
  const t = texts().player;
  let audio: HTMLAudioElement;
  let channel: BroadcastChannel;
  let queue = $state<Playable[]>([]);
  let index = $state(0);
  let problem = $state("");
  let retry = $state(false);
  let paused = $state(true);
  let time = $state(0);
  /** Zero while the browser does not know how long the track is. */
  let length = $state(0);
  /** Where the slider is held, before they let go of it. */
  let held = $state<number>();
  let volume = $state(1);
  let muted = $state(false);
  /** The browser is waiting for sound it was asked for. */
  let waiting = $state(false);
  const buffering = () => (waiting = true);
  const settled = () => (waiting = false);
  const at = $derived(held ?? Math.min(time, length || time));
  const percent = $derived(
    new Intl.NumberFormat(ctx.session.locale, { style: "percent" }),
  );
  const current = $derived(queue[index]);
  $effect(() => {
    onnow(current ? { id: current.id, paused } : undefined);
  });
  $effect(() => {
    ctx.window.setPlaying?.(
      current
        ? {
            title: current.title,
            by: current.artists,
            cover: artworkUrl(ctx.api, current.artwork, 128),
            paused,
            toggle,
            ...(index + 1 < queue.length && {
              next: () => {
                go(index + 1);
              },
            }),
            show: () => {
              onshow(current);
            },
          }
        : null,
    );
  });
  const keysOf = mediaKeys({
    play: () => {
      if (audio.paused) toggle();
    },
    pause: () => {
      audio.pause();
    },
    previous,
    next: () => {
      go(index + 1);
    },
    seek,
  });
  $effect(() => {
    if (current)
      keysOf.show(
        current,
        artworkUrl(ctx.api, current.artwork, 600),
        index + 1 < queue.length,
      );
    else keysOf.clear();
  });
  $effect(() => {
    if (current) keysOf.state(paused);
  });
  /** The browser counts on from here by itself, so it hears only of a change. */
  const place = () => {
    if (current) keysOf.position(audio.currentTime, length);
  };

  const path = (track: Playable) =>
    // eslint-disable-next-line stube/generated-client -- the media element's address, and its HEAD check
    "/api/music/v1/tracks/" + track.id + "/stream";

  export function play(tracks: Playable[], start: number) {
    queue = tracks;
    go(start);
  }

  /** Stops and forgets the queue once the caller may no longer hear the current track. */
  export async function check() {
    const track = queue[index];
    if (!track) return;
    const status = await probe(track);
    if (queue[index] !== track || (status !== 403 && status !== 404)) return;
    stop();
    queue = [];
    retry = false;
    problem = t.trackGone;
  }

  function resume() {
    // A refusal shows as the paused control, a failed load as the `error` event.
    void audio.play().catch(() => undefined);
  }

  export function toggle() {
    // A track that failed stays failed until it is loaded again.
    if (audio.error) go(index);
    else if (audio.paused) resume();
    else audio.pause();
  }

  function seek(to: number) {
    audio.currentTime = Math.min(Math.max(to, 0), length);
    time = audio.currentTime;
    held = undefined;
  }

  const STEPS: Partial<Record<string, number>> = {
    ArrowLeft: -5,
    ArrowDown: -5,
    ArrowRight: 5,
    ArrowUp: 5,
  };

  /** A slider's own arrows step by one second, which is too little to get anywhere. */
  function keys(event: KeyboardEvent) {
    const step = STEPS[event.key];
    if (event.key === " ") toggle();
    else if (step !== undefined) seek(audio.currentTime + step);
    else return;
    event.preventDefault();
  }

  function go(next: number) {
    const track = queue[next];
    if (!track) return;
    index = next;
    problem = "";
    retry = false;
    audio.src = ctx.api.mediaUrl(path(track));
    resume();
  }

  function stop() {
    audio.pause();
    audio.removeAttribute("src");
    audio.load();
  }

  async function probe(track: Playable): Promise<number> {
    try {
      return (await ctx.api.fetch(path(track), { method: "HEAD" })).status;
    } catch {
      return 0;
    }
  }

  /** A media element says little about why it failed, so ask the server. */
  async function failed() {
    const track = queue[index];
    const code = audio.error?.code;
    if (!track || code === undefined) return;
    const status = await probe(track);
    if (queue[index] !== track) return;
    const reason =
      status === 403 || status === 404
        ? t.gone
        : status === 503
          ? t.away
          : status === 200 && code !== MediaError.MEDIA_ERR_NETWORK
            ? t.format
            : "";
    if (reason && index + 1 < queue.length) {
      ctx.toast(t.skipped(track.title, reason), { kind: "error" });
      go(index + 1);
    } else {
      retry = !reason;
      problem = t.failed(track.title, reason || t.notLoaded);
    }
  }

  function previous() {
    if (index > 0 && audio.currentTime <= 3) go(index - 1);
    else {
      audio.currentTime = 0;
      resume();
    }
  }

  onMount(() => {
    // Only one player of this browser sounds at a time, in another window or tab too.
    channel = new BroadcastChannel("stube.music.player");
    channel.onmessage = () => {
      audio.pause();
    };
    return () => {
      channel.close();
      stop();
      keysOf.clear();
    };
  });
</script>

<section aria-label={t.label} hidden={!current && !problem}>
  {#if problem}
    <p role="alert">{problem}</p>
    {#if retry}
      <div>
        <Button
          onclick={() => {
            go(index);
          }}
        >
          {t.tryAgain}
        </Button>
      </div>
    {/if}
  {/if}
  <div class="controls" role="group" aria-label={t.playback} hidden={!current}>
    <div class="now">
      {#if current}
        <div class="cover">
          <Cover src={artworkUrl(ctx.api, current.artwork, 128)} icon="music" />
        </div>
      {/if}
      <p role="status">
        {#if current}
          <span class="title">{current.title}</span>
          <span class="by">
            <span>{current.artists}</span>
            {#if waiting}<span>{t.loading}</span>{/if}
          </span>
        {/if}
      </p>
    </div>
    <div class="transport">
      <IconButton
        label={t.previous}
        icon="previous"
        size="lg"
        onclick={previous}
      />
      <IconButton
        class="main"
        label={paused ? t.play : t.pause}
        icon={paused ? "play" : "pause"}
        size="lg"
        onclick={toggle}
      />
      <IconButton
        label={t.next}
        icon="next"
        size="lg"
        disabled={index + 1 >= queue.length}
        onclick={() => {
          go(index + 1);
        }}
      />
    </div>
    <div class="seek">
      <span aria-hidden="true">{clock(at)}</span>
      <input
        type="range"
        aria-label={t.position}
        aria-valuetext={t.of(clock(at), clock(length))}
        min="0"
        max={length}
        step="any"
        value={at}
        disabled={!length}
        onkeydown={keys}
        oninput={(event) => {
          held = event.currentTarget.valueAsNumber;
        }}
        onchange={(event) => {
          seek(event.currentTarget.valueAsNumber);
        }}
      />
      <span aria-hidden="true">{length ? clock(length) : ""}</span>
    </div>
    <div class="volume">
      <IconButton
        label={muted ? t.unmute : t.mute}
        icon={muted ? "volume-off" : "volume"}
        onclick={() => {
          muted = !muted;
        }}
      />
      <input
        type="range"
        aria-label={t.volume}
        aria-valuetext={muted ? t.muted : percent.format(volume)}
        min="0"
        max="1"
        step="0.05"
        bind:value={volume}
        oninput={() => {
          muted = false;
        }}
      />
    </div>
    <audio
      bind:this={audio}
      onplay={() => {
        paused = false;
        channel.postMessage("play");
      }}
      onpause={() => {
        settled();
        paused = true;
        place();
      }}
      onemptied={() => {
        settled();
        paused = true;
        time = 0;
        length = 0;
        held = undefined;
        place();
      }}
      ondurationchange={() => {
        length = Number.isFinite(audio.duration) ? audio.duration : 0;
        place();
      }}
      onseeked={place}
      ontimeupdate={() => {
        time = audio.currentTime;
      }}
      bind:volume
      bind:muted
      onloadstart={buffering}
      onwaiting={buffering}
      oncanplay={settled}
      onplaying={() => {
        settled();
        place();
      }}
      onended={() => {
        go(index + 1);
      }}
      onerror={() => {
        settled();
        // The element may still say that it plays.
        paused = true;
        void failed();
      }}
    ></audio>
  </div>
</section>

<style>
  section {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-2) var(--space-3);
    border-top: 1px solid var(--line);
    background: var(--surface-raised);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .now {
    grid-area: now;
    justify-self: stretch;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }
  .cover {
    flex: none;
    inline-size: var(--space-12);
  }
  [role="status"] {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  /* A long title stands whole in its row above, and must not make the player taller. */
  .by {
    display: flex;
    gap: var(--space-2);
  }
  /* The note gives no width to a long name. */
  .by > :nth-child(2) {
    flex: none;
  }
  .title,
  .by > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  span {
    color: var(--ink-muted);
  }
  .title {
    color: var(--ink);
    font: var(--type-body-strong);
  }
  .controls {
    display: grid;
    grid-template-areas: "now" "seek" "transport";
    grid-template-columns: minmax(0, 1fr);
    justify-items: center;
    gap: var(--space-1);
  }
  .transport {
    grid-area: transport;
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .transport > :global(.main) {
    inline-size: calc(var(--control-lg) + var(--space-2));
    block-size: calc(var(--control-lg) + var(--space-2));
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
  }
  .transport > :global(.main:hover) {
    background: var(--accent-hover);
    color: var(--on-accent);
  }
  .seek {
    grid-area: seek;
    justify-self: stretch;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .seek span {
    font: var(--type-meta);
    font-variant-numeric: tabular-nums;
  }
  input {
    min-width: 0;
    margin: 0;
    min-block-size: var(--control-lg);
    accent-color: var(--accent);
    border-radius: var(--radius-sm);
  }
  input:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .seek input {
    flex: 1;
  }
  .volume {
    grid-area: volume;
    display: none;
    align-items: center;
    gap: var(--space-2);
  }
  /* A browser with large text has a large rem too: the volume stays while there is room for it. */
  @container (min-width: 640px) {
    .controls {
      grid-template-areas: "now" "seek" "transport" "volume";
    }
    .volume {
      display: flex;
    }
  }
  @container (min-width: 40rem) {
    .controls {
      grid-template-areas:
        "now transport volume"
        "now seek volume";
      grid-template-columns: minmax(0, 1fr) minmax(0, 2fr) minmax(0, 1fr);
      column-gap: var(--space-4);
    }
    .volume {
      display: flex;
      justify-self: end;
    }
  }
  /* Only a few words fit on a line: the buttons come first and the list keeps its room. */
  @container (max-width: 14em) {
    section {
      flex: none;
      box-sizing: border-box;
      max-block-size: 60%;
      overflow-y: auto;
    }
    .controls {
      grid-template-areas: "transport" "seek" "now";
    }
    .cover {
      display: none;
    }
    .by {
      flex-wrap: wrap;
    }
  }
  [hidden] {
    display: none;
  }
</style>
