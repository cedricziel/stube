<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./types.ts";

  /**
   * The cover of an album, or a placeholder. It is a square as wide as the element around it, so
   * nothing moves when the picture arrives.
   */
  let {
    src,
    icon,
    alt = "",
  }: {
    src: string | null;
    /** What the placeholder shows. */
    icon: IconName;
    /** Stays empty where the name of the album stands beside the cover. */
    alt?: string;
  } = $props();
</script>

<span class="cover">
  {#if src}
    <img {src} {alt} loading="lazy" />
  {:else}
    <span class="placeholder"><Icon name={icon} size="lg" /></span>
  {/if}
</span>

<style>
  .cover {
    display: block;
    aspect-ratio: 1;
    overflow: hidden;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .placeholder {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--ink-muted);
  }
</style>
