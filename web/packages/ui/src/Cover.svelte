<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./types.ts";

  /**
   * The cover of an album, or a placeholder. It is a square as wide as the element around it, so
   * nothing moves when the picture arrives. The name of the album stands beside it, so it has no text.
   */
  let {
    src,
    icon,
    shape = "square",
  }: {
    src: string | null;
    /** What the placeholder shows. */
    icon: IconName;
    /** `round` for the face of a person. */
    shape?: "square" | "round";
  } = $props();
</script>

<span class={["cover", { round: shape === "round" }]}>
  {#if src}
    <img {src} alt="" loading="lazy" />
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
  .round {
    border-radius: var(--radius-full);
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
