<script lang="ts">
  import { photosTexts } from "./texts/index.ts";

  /** How many albums have something new, on a switch or a section; nothing when none has. */
  let { count }: { count: number } = $props();
  const texts = photosTexts();
</script>

{#if count > 0}
  <span class="new">
    {count}<span class="spoken">{` ${texts.news.spoken}`}</span>
  </span>
{/if}

<style>
  .new {
    padding: 0 var(--space-2);
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .spoken {
    position: absolute;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
