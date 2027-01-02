<script lang="ts">
  import type { Playing } from "@stube/sdk";
  import { Cover, IconButton } from "@stube/ui";
  import { texts } from "../texts/index.ts";

  const t = texts().player;

  let {
    sound,
    cover,
    app,
    place,
    onshow,
  }: {
    sound: Playing;
    cover: string | null;
    /** The name of the app that plays. */
    app: string;
    /** Above a phone's bar, in the dock, or in a dock at the side, which has no room for words. */
    place: "phone" | "dock" | "side";
    onshow: () => void;
  } = $props();

  const label = $derived(
    t.show([sound.title, sound.by].filter(Boolean).join(", "), app),
  );
</script>

<div class={["player", place]} role="group" aria-label={t.label} data-playing>
  {#if place === "side"}
    <IconButton {label} icon="music" size="lg" onclick={onshow}>
      {#snippet face()}
        <span class="cover"><Cover src={cover} icon="music" /></span>
      {/snippet}
    </IconButton>
  {:else}
    <button type="button" class="show" aria-label={label} onclick={onshow}>
      <span class="cover"><Cover src={cover} icon="music" /></span>
      <span class="words">
        <span class="title">{sound.title}</span>
        {#if place === "phone" && sound.by}
          <span class="by">{sound.by}</span>
        {/if}
      </span>
    </button>
  {/if}
  <IconButton
    label={sound.paused ? t.play : t.pause}
    icon={sound.paused ? "play" : "pause"}
    size="lg"
    onclick={() => {
      sound.toggle();
    }}
  />
  {#if place === "dock"}
    <IconButton
      label={t.next}
      icon="next"
      size="lg"
      disabled={!sound.next}
      onclick={() => sound.next?.()}
    />
  {/if}
</div>

<style>
  .player {
    display: flex;
    flex: none;
    align-items: center;
    font: var(--type-body);
  }
  .side {
    flex-direction: column;
  }
  /* Gives way to the apps, as the search field does. */
  .dock {
    flex: 0 50 18rem;
    min-inline-size: min-content;
  }
  .phone {
    container-type: inline-size;
    grid-area: playing;
    padding: var(--space-1) var(--space-2);
    border-block-start: 1px solid var(--edge);
    background: var(--surface-raised);
    z-index: var(--layer-dock);
  }
  .show {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-3);
    min-inline-size: 0;
    min-block-size: var(--control-lg);
    padding: 0 var(--space-1);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .show:hover {
    background: var(--surface-hover);
  }
  .show:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .cover {
    flex: none;
    inline-size: var(--space-8);
  }
  .phone .cover {
    inline-size: var(--space-10);
  }
  .words {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }
  .dock .words {
    /* The title must not hold the player open. */
    contain: inline-size;
  }
  .title,
  .by {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .by {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  /* The text is large for the window: one line, as tall as the buttons. */
  @container (width < 14em) {
    .phone .by {
      display: none;
    }
  }
</style>
