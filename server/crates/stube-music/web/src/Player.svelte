<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Cover, IconButton } from "@stube/ui";
  import { artworkUrl } from "./artwork.ts";
  import { clock, type Playable } from "./player.ts";
  import { texts } from "./texts/index.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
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
  const at = $derived(held ?? Math.min(time, length || time));
  const percent = $derived(
    new Intl.NumberFormat(ctx.session.locale, { style: "percent" }),
  );
  const current = $derived(queue[index]);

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

  function toggle() {
    if (audio.paused) resume();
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
    };
  });
</script>

<section aria-label={t.label} hidden={!current && !problem}>
  <div class="now">
    {#if current}
      <div class="cover">
        <Cover src={artworkUrl(ctx.api, current.artwork, 128)} icon="music" />
      </div>
    {/if}
    <p role="status">
      {#if current}
        <span class="title">{current.title}</span>
        <span>{current.artists}</span>
      {/if}
    </p>
  </div>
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
    <div class="transport">
      <IconButton
        label={t.previous}
        icon="previous"
        size="lg"
        onclick={previous}
      />
      <IconButton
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
    <label class="volume">
      <span>{t.volume}</span>
      <input
        type="range"
        aria-valuetext={percent.format(volume)}
        min="0"
        max="1"
        step="0.05"
        bind:value={volume}
      />
    </label>
    <audio
      bind:this={audio}
      onplay={() => {
        paused = false;
        channel.postMessage("play");
      }}
      onpause={() => {
        paused = true;
      }}
      onemptied={() => {
        paused = true;
        time = 0;
        length = 0;
        held = undefined;
      }}
      ondurationchange={() => {
        length = Number.isFinite(audio.duration) ? audio.duration : 0;
      }}
      ontimeupdate={() => {
        time = audio.currentTime;
      }}
      bind:volume
      onended={() => {
        go(index + 1);
      }}
      onerror={() => void failed()}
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
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .cover {
    flex: none;
    inline-size: var(--space-12);
  }
  [role="status"] {
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-2);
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
    grid-template-areas: "seek" "transport";
    justify-items: center;
    gap: var(--space-1);
  }
  .transport {
    grid-area: transport;
    display: flex;
    gap: var(--space-4);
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
    font: var(--type-meta);
  }
  @container (min-width: 40rem) {
    .controls {
      grid-template-areas: ". transport volume" "seek seek seek";
      grid-template-columns: 1fr auto 1fr;
    }
    .volume {
      display: flex;
      justify-self: end;
    }
  }
  [hidden] {
    display: none;
  }
</style>
