<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { IconButton } from "@stube/ui";
  import type { Playable } from "./player.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
  let audio: HTMLAudioElement;
  let queue = $state<Playable[]>([]);
  let index = $state(0);
  const current = $derived(queue[index]);

  const path = (track: Playable) =>
    "/api/music/v1/tracks/" + track.id + "/stream";

  export function play(tracks: Playable[], start: number) {
    queue = tracks;
    go(start);
  }

  function resume() {
    // The media controls show a refusal or a failed load as paused.
    void audio.play().catch(() => undefined);
  }

  function go(next: number) {
    const track = queue[next];
    if (!track) return;
    index = next;
    audio.src = ctx.api.mediaUrl(path(track));
    resume();
  }

  function stop() {
    audio.pause();
    audio.removeAttribute("src");
    audio.load();
  }

  function previous() {
    if (index > 0 && audio.currentTime <= 3) go(index - 1);
    else {
      audio.currentTime = 0;
      resume();
    }
  }

  onMount(() => stop);
</script>

<section aria-label="Player" hidden={!current}>
  <p role="status">
    {#if current}
      <span class="title">{current.title}</span>
      <span>{current.artists}</span>
    {/if}
  </p>
  <div class="controls">
    <IconButton label="Previous track" icon="previous" onclick={previous} />
    <audio
      bind:this={audio}
      controls
      aria-label="Playback"
      onended={() => {
        go(index + 1);
      }}
    ></audio>
    <IconButton
      label="Next track"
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
  [role="status"] {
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
