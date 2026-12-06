<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WindowEntry, Windows } from "../../src/context/windows.ts";
  import { compactQuery } from "../../src/desktop/compact.ts";
  import Desktop from "../../src/desktop/Desktop.svelte";

  let {
    windows,
    content,
  }: { windows: Windows; content: Snippet<[WindowEntry]> } = $props();
  // As in App.svelte: the breakpoint decides, live.
  const compact = compactQuery();
</script>

<Desktop {windows} {content} compact={compact.current} />
