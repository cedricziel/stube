<script lang="ts">
  import type { Booted } from "./boot/boot.ts";

  // The windows and dock arrive with the loader (16.3), the frame (19.2) and the dock (20).
  let { booted }: { booted: Booted } = $props();
</script>

<main
  class="desktop"
  aria-label="Desktop of {booted.manifest.household.name}"
></main>

<style>
  .desktop {
    position: fixed;
    inset: 0;
    background: var(--desktop);
  }
</style>
