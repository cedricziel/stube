<script lang="ts">
  import { Icon } from "@stube/ui";
  import { initials } from "./words.ts";

  let {
    name,
    photo,
    large = false,
  }: {
    name: string;
    /** Where the picture is. Without one, or when it does not load, the initials show. */
    photo?: string | undefined;
    large?: boolean;
  } = $props();
  let failed = $state<string>();
  const letters = $derived(initials(name));
</script>

<span class={["avatar", { large }]} aria-hidden="true">
  {#if photo && photo !== failed}
    <img
      src={photo}
      alt=""
      loading="lazy"
      draggable="false"
      onerror={() => (failed = photo)}
    />
  {:else if letters}<span class="letters">{letters}</span>{:else}<Icon
      name="user"
    />{/if}
</span>

<style>
  .avatar {
    container-type: size;
    display: grid;
    flex: none;
    place-items: center;
    overflow: hidden;
    inline-size: var(--space-10);
    block-size: var(--space-10);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
    font: var(--type-label);
  }
  :global([aria-selected="true"]) .avatar {
    background: var(--surface-raised);
  }
  img {
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }
  /* The letters grow with the text until they fill the circle, also in a wide font of the device. */
  .letters {
    font-size: min(1em, var(--avatar-letters, 36cqi));
  }
  .large {
    inline-size: var(--avatar, calc(var(--space-12) * 2));
    block-size: var(--avatar, calc(var(--space-12) * 2));
    font: var(--avatar-font, var(--type-display));
  }
</style>
