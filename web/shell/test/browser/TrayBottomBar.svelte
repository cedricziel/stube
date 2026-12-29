<script lang="ts">
  import type { Progress } from "../../src/context/progress.ts";
  import type { Windows } from "../../src/context/windows.ts";
  import BottomBar from "../../src/dock/BottomBar.svelte";
  import ProgressTray from "../../src/dock/ProgressTray.svelte";

  let { windows, progress }: { windows: Windows; progress: Progress } =
    $props();
</script>

<BottomBar {windows} onhome={() => undefined} onsearch={() => undefined}>
  {#snippet end()}
    <ProgressTray {progress} moduleName={(id: string): string => id} />
  {/snippet}
</BottomBar>
