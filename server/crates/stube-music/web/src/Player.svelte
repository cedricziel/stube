<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Cover, IconButton } from "@stube/ui";
  import { artworkUrl } from "./artwork.ts";
  import type { Playable } from "./player.ts";
  import { texts } from "./texts/index.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
  const t = texts().player;
  let audio: HTMLAudioElement;
  let channel: BroadcastChannel;
  let queue = $state<Playable[]>([]);
  let index = $state(0);
  let problem = $state("");
  let retry = $state(false);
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
  <div class="controls" hidden={!current}>
    <IconButton label={t.previous} icon="previous" onclick={previous} />
    <audio
      bind:this={audio}
      controls
      aria-label={t.playback}
      onplay={() => {
        channel.postMessage("play");
      }}
      onended={() => {
        go(index + 1);
      }}
      onerror={() => void failed()}
    ></audio>
    <IconButton
      label={t.next}
      icon="next"
      disabled={index + 1 >= queue.length}
      onclick={() => {
        go(index + 1);
      }}
    />
  </div>
</section>

<style>
  section {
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
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  audio {
    flex: 1;
    min-width: 0;
  }
  [hidden] {
    display: none;
  }
</style>
