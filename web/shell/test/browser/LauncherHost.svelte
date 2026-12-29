<script lang="ts">
  import type { ComponentProps } from "svelte";
  import Launcher from "../../src/launcher/Launcher.svelte";

  let {
    shell,
    apps,
    onopen,
    fullscreen = false,
  }: ComponentProps<typeof Launcher> = $props();
  let open = $state(true);
</script>

<button
  onclick={() => {
    open = true;
  }}
>
  Open launcher
</button>
<Launcher bind:open {shell} {apps} {onopen} {fullscreen} />
